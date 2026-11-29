//! The tile cache and the renderer.
//!
//! What the renderer draws is checked against a plain reference: the whole
//! image taken through the same colour conversions in one piece, with no
//! tiles and no cache, and its own arithmetic for the rotation.

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, bw_tone, colour_tone, load, progress, toned_tone, write_file};
use pe_color::{Ch, FromWorking, IccProfile, ToWorking, quantize_u8};
use pe_engine::{
    CacheKey, Develop, DisplayTile, EditDoc, EngineError, GUTTER, Geometry, LevelAt, Linearizer,
    Raster, Renderer, Scan, ScanMemory, TILE, TileCache, TileId, Tone, build_reduced, cache_budget,
    reduced_bytes_needed, render_preview,
};
use pe_io::{SampleDepth, Samples};
use pe_testkit::{Chan, Depth, Endian, PageSpec, Strips, write_tiff};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Barrier};
use std::thread;

const GIB: u64 = 1 << 30;

// ---------------------------------------------------------------- helpers

/// A pattern scan loaded from a generated file.
fn scan_of(width: u32, height: u32, depth: Depth, chan: Chan, icc: Option<&IccProfile>) -> Scan {
    let dir = tempfile::tempdir().unwrap();
    let spec = PageSpec {
        strips: Strips::Rows(64),
        icc: icc.map(|p| p.bytes().to_vec()),
        ..PageSpec::new(width, height, depth, chan)
    };
    let path = write_file(dir.path(), "scan.tif", &write_tiff(&[spec], Endian::Little));
    let mem = ScanMemory::new(512 * MIB);
    load(&path, &mem, &Linearizer::identity()).unwrap()
}

fn srgb_scan(width: u32, height: u32) -> Scan {
    scan_of(
        width,
        height,
        Depth::U8,
        Chan::Rgb,
        Some(&IccProfile::srgb()),
    )
}

fn big_cache() -> Arc<TileCache> {
    Arc::new(TileCache::new(256 * MIB))
}

fn turned(quarter_turns: u8) -> EditDoc {
    EditDoc {
        geometry: Geometry {
            quarter_turns,
            ..Default::default()
        },
        ..EditDoc::default()
    }
}

/// The source pixel that lands at output (x, y) after `turns` clockwise
/// quarter turns of a `w` × `h` image. Written out here, not taken from the
/// engine, so the two are checked against each other.
fn source_xy(turns: u8, x: u32, y: u32, w: u32, h: u32) -> (u32, u32) {
    match turns {
        0 => (x, y),
        1 => (y, h - 1 - x),
        2 => (w - 1 - x, h - 1 - y),
        3 => (w - 1 - y, x),
        _ => unreachable!(),
    }
}

fn turned_size(turns: u8, w: u32, h: u32) -> (u32, u32) {
    if turns % 2 == 1 { (h, w) } else { (w, h) }
}

/// The reference: level 0 turned, then every row through input profile →
/// working space → display profile → dithered 8 bits, in one piece.
fn reference_rgb(
    scan: &Scan,
    input: &IccProfile,
    display: &IccProfile,
    turns: u8,
) -> (u32, u32, Vec<u8>) {
    let level = &scan.level0;
    let (w, h, n) = (level.width, level.height, usize::from(level.channels));
    let ch = if n == 1 { Ch::Gray } else { Ch::Rgb };
    let to_working = ToWorking::new(input, ch).unwrap();
    let from_working = FromWorking::new(display, ch, Ch::Rgb).unwrap();
    let (out_w, out_h) = turned_size(turns, w, h);

    let mut rgb = vec![0u8; out_w as usize * out_h as usize * 3];
    let mut working = vec![0.0f32; out_w as usize * n];
    let mut encoded = vec![0.0f32; out_w as usize * 3];
    for y in 0..out_h {
        let at = |x: u32| {
            let (sx, sy) = source_xy(turns, x, y, w, h);
            (sy as usize * w as usize + sx as usize) * n
        };
        match &level.samples {
            Samples::U8(s) => {
                let row: Vec<u8> = (0..out_w)
                    .flat_map(|x| s[at(x)..][..n].iter().copied())
                    .collect();
                to_working.apply_u8(&row, &mut working);
            }
            Samples::U16(s) => {
                let row: Vec<u16> = (0..out_w)
                    .flat_map(|x| s[at(x)..][..n].iter().copied())
                    .collect();
                to_working.apply_u16(&row, &mut working);
            }
        }
        from_working.apply(&working, &mut encoded);
        let row_len = out_w as usize * 3;
        quantize_u8(
            &encoded,
            &mut rgb[y as usize * row_len..][..row_len],
            0,
            y,
            3,
        );
    }
    (out_w, out_h, rgb)
}

/// Pixel (x, y) of a display tile, where −1 and `width`/`height` are the
/// border.
fn px(tile: &DisplayTile, x: i64, y: i64) -> [u8; 4] {
    let stride = i64::from(tile.width + 2 * GUTTER);
    let at = ((y + i64::from(GUTTER)) * stride + x + i64::from(GUTTER)) as usize * 4;
    [
        tile.rgba[at],
        tile.rgba[at + 1],
        tile.rgba[at + 2],
        tile.rgba[at + 3],
    ]
}

fn assert_tile_shape(tile: &DisplayTile) {
    let pixels = (tile.width + 2 * GUTTER) as usize * (tile.height + 2 * GUTTER) as usize;
    assert_eq!(tile.rgba.len(), pixels * 4, "tile {:?}", tile.id);
}

/// Every display tile of a level, drawn and put together: width, height,
/// RGB. Alpha is checked to be opaque on the way.
fn assemble(r: &Renderer, doc: &EditDoc, level: u8, display: &IccProfile) -> (u32, u32, Vec<u8>) {
    let (out_w, out_h) = r.output_size(doc, level);
    let mut rgb = vec![0u8; out_w as usize * out_h as usize * 3];
    let mut covered = 0usize;
    for id in r.tiles_in(doc, level, 0, 0, out_w, out_h) {
        let tile = r.display_tile(doc, id, display).unwrap();
        assert_eq!(tile.id, id);
        assert_tile_shape(&tile);
        for y in 0..tile.height {
            for x in 0..tile.width {
                let [red, green, blue, alpha] = px(&tile, i64::from(x), i64::from(y));
                assert_eq!(alpha, 255);
                let (ox, oy) = (id.tx * TILE + x, id.ty * TILE + y);
                let at = (oy as usize * out_w as usize + ox as usize) * 3;
                rgb[at..at + 3].copy_from_slice(&[red, green, blue]);
            }
        }
        covered += tile.width as usize * tile.height as usize;
    }
    assert_eq!(
        covered,
        out_w as usize * out_h as usize,
        "tiles cover the image once"
    );
    (out_w, out_h, rgb)
}

fn key(scan: u64, n: u32) -> CacheKey {
    CacheKey {
        scan,
        input: 7,
        reduced: 0,
        id: TileId {
            level: 0,
            tx: n,
            ty: 0,
        },
    }
}

/// A tile of 1000 values: 4000 bytes.
const TILE_BYTES: u64 = 4000;

fn tile_of(value: f32) -> Arc<[f32]> {
    Arc::from(vec![value; 1000])
}

/// Asks the cache for `k`; says whether `make` ran.
fn fetch(cache: &TileCache, k: CacheKey) -> bool {
    let mut made = false;
    cache
        .get_or_insert(k, || {
            made = true;
            Ok(tile_of(1.0))
        })
        .unwrap();
    made
}

// ------------------------------------------------------------------ cache

#[test]
fn cache_budget_values() {
    assert_eq!(cache_budget(8 * GIB), GIB);
    assert_eq!(cache_budget(32 * GIB), 4 * GIB);
    assert_eq!(cache_budget(GIB), 256 * MIB);
}

#[test]
fn cache_evicts_least_recent_and_stays_under_budget() {
    let budget = 3 * TILE_BYTES;
    let cache = TileCache::new(budget);
    for n in 1..=5 {
        assert!(fetch(&cache, key(1, n)), "key {n} is new");
        assert!(cache.bytes_used() <= budget);
    }
    assert_eq!(cache.bytes_used(), budget);
    assert!(!fetch(&cache, key(1, 5)), "the fifth is still there");
    assert!(fetch(&cache, key(1, 1)), "the first was evicted");
    assert!(cache.bytes_used() <= budget);

    // The cache now holds 4, 5 and 1 (bringing 1 back pushed 3 out). Using
    // an entry keeps it: 4 is the oldest, but it is touched before the next
    // insert, so 5 goes instead.
    assert!(!fetch(&cache, key(1, 4)));
    assert!(fetch(&cache, key(1, 9)));
    assert!(
        !fetch(&cache, key(1, 4)),
        "a used entry outlives an idle one"
    );
    assert!(fetch(&cache, key(1, 5)));

    cache.clear();
    assert_eq!(cache.bytes_used(), 0);
}

#[test]
fn failed_make_caches_nothing() {
    let cache = TileCache::new(MIB);
    let failed = cache.get_or_insert(key(1, 1), || Err(EngineError::Cancelled));
    assert!(matches!(failed, Err(EngineError::Cancelled)));
    assert_eq!(cache.bytes_used(), 0);
    assert!(fetch(&cache, key(1, 1)), "make runs again after a failure");
    assert_eq!(cache.bytes_used(), TILE_BYTES);
}

#[test]
fn cache_keeps_only_the_named_scan() {
    let cache = TileCache::new(MIB);
    cache.set_scan(1);
    assert!(fetch(&cache, key(1, 1)));
    let other = cache.get_or_insert(key(2, 1), || Ok(tile_of(5.0))).unwrap();
    assert_eq!(other.len(), 1000, "the other scan still gets its tile");
    assert_eq!(other[0], 5.0);
    assert_eq!(cache.bytes_used(), TILE_BYTES, "but only the first is kept");
    assert!(fetch(&cache, key(2, 1)), "nothing was stored for scan 2");
    assert!(!fetch(&cache, key(1, 1)));

    cache.set_scan(2);
    assert_eq!(cache.bytes_used(), 0);
    assert!(fetch(&cache, key(2, 1)));
    assert_eq!(cache.bytes_used(), TILE_BYTES);
    assert!(fetch(&cache, key(1, 1)), "scan 1 is no longer stored");
    assert_eq!(cache.bytes_used(), TILE_BYTES);
}

#[test]
fn racing_makes_share_the_first_insert() {
    let cache = TileCache::new(MIB);
    // Both threads are inside `make` before either returns, so both missed.
    let both_inside = Barrier::new(2);
    let (a, b) = thread::scope(|s| {
        let get = |value: f32| {
            let (cache, both_inside) = (&cache, &both_inside);
            s.spawn(move || {
                cache
                    .get_or_insert(key(1, 1), || {
                        both_inside.wait();
                        Ok(tile_of(value))
                    })
                    .unwrap()
            })
        };
        let (a, b) = (get(1.0), get(2.0));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert!(Arc::ptr_eq(&a, &b), "both callers hold the stored tile");
    assert_eq!(cache.bytes_used(), TILE_BYTES);
}

// --------------------------------------------------------------- renderer

#[test]
fn renderer_can_be_shared_between_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Renderer>();
    shared::<TileCache>();
}

#[test]
fn edge_tiles_are_partial() {
    let r = Renderer::new(srgb_scan(600, 400), big_cache());
    let doc = EditDoc::default();
    assert_eq!(r.output_size(&doc, 0), (600, 400));
    let tiles = r.tiles_in(&doc, 0, 0, 0, 600, 400);
    let id = |tx| TileId {
        level: 0,
        tx,
        ty: 0,
    };
    assert_eq!(tiles, vec![id(0), id(1)]);

    let first = r.display_tile(&doc, tiles[0], &IccProfile::srgb()).unwrap();
    assert_eq!((first.width, first.height), (512, 400));
    assert_tile_shape(&first);
    let second = r.display_tile(&doc, tiles[1], &IccProfile::srgb()).unwrap();
    assert_eq!((second.width, second.height), (88, 400));
    assert_tile_shape(&second);
    assert_eq!(r.working_tile(&doc, tiles[1]).unwrap().len(), 88 * 400 * 3);

    // Only the tiles a rectangle touches; one that touches none is empty.
    assert_eq!(r.tiles_in(&doc, 0, 0, 0, 512, 400), vec![id(0)]);
    assert_eq!(r.tiles_in(&doc, 0, 512, 10, 513, 11), vec![id(1)]);
    assert_eq!(r.tiles_in(&doc, 0, 600, 0, 700, 400), vec![]);
    assert_eq!(r.tiles_in(&doc, 0, 100, 100, 100, 100), vec![]);

    // A tile that does not exist is an error, not a panic.
    assert!(r.display_tile(&doc, id(2), &IccProfile::srgb()).is_err());
    assert!(r.working_tile(&doc, id(2)).is_err());
    let no_level = TileId {
        level: 9,
        tx: 0,
        ty: 0,
    };
    assert!(r.display_tile(&doc, no_level, &IccProfile::srgb()).is_err());
    assert!(r.working_tile(&doc, no_level).is_err());
}

#[test]
fn gutter_holds_the_neighbours_pixels() {
    let scan = srgb_scan(1100, 600);
    let display = IccProfile::srgb();
    for turns in [0u8, 1] {
        let r = Renderer::new(scan.clone(), big_cache());
        let doc = turned(turns);
        let (out_w, out_h) = r.output_size(&doc, 0);
        assert_eq!((out_w, out_h), turned_size(turns, 1100, 600));
        let tile = |tx, ty| {
            let id = TileId { level: 0, tx, ty };
            r.display_tile(&doc, id, &display).unwrap()
        };
        let (t00, t10, t01) = (tile(0, 0), tile(1, 0), tile(0, 1));
        assert_eq!((t00.width, t00.height), (512, 512));

        // Left and right neighbours.
        for y in 0..i64::from(t00.height) {
            assert_eq!(px(&t00, 512, y), px(&t10, 0, y), "turns {turns} y {y}");
            assert_eq!(px(&t10, -1, y), px(&t00, 511, y), "turns {turns} y {y}");
        }
        // Upper and lower neighbours.
        for x in 0..i64::from(t00.width) {
            assert_eq!(px(&t00, x, 512), px(&t01, x, 0), "turns {turns} x {x}");
            assert_eq!(px(&t01, x, -1), px(&t00, x, 511), "turns {turns} x {x}");
        }
        // The corner of the border is the diagonal neighbour's pixel.
        let t11 = tile(1, 1);
        assert_eq!(px(&t00, 512, 512), px(&t11, 0, 0));
        assert_eq!(px(&t11, -1, -1), px(&t00, 511, 511));

        // At the outer edges of the image the border repeats the edge
        // pixel. Checked on every tile of the image.
        for id in r.tiles_in(&doc, 0, 0, 0, out_w, out_h) {
            let t = r.display_tile(&doc, id, &display).unwrap();
            let (w, h) = (i64::from(t.width), i64::from(t.height));
            let (x0, y0) = (id.tx * TILE, id.ty * TILE);
            let at_left = x0 == 0;
            let at_top = y0 == 0;
            let at_right = x0 + t.width == out_w;
            let at_bottom = y0 + t.height == out_h;
            for y in 0..h {
                if at_left {
                    assert_eq!(px(&t, -1, y), px(&t, 0, y), "{id:?} left");
                }
                if at_right {
                    assert_eq!(px(&t, w, y), px(&t, w - 1, y), "{id:?} right");
                }
            }
            for x in 0..w {
                if at_top {
                    assert_eq!(px(&t, x, -1), px(&t, x, 0), "{id:?} top");
                }
                if at_bottom {
                    assert_eq!(px(&t, x, h), px(&t, x, h - 1), "{id:?} bottom");
                }
            }
            if at_left && at_top {
                assert_eq!(px(&t, -1, -1), px(&t, 0, 0), "{id:?} corner");
            }
            if at_right && at_bottom {
                assert_eq!(px(&t, w, h), px(&t, w - 1, h - 1), "{id:?} corner");
            }
        }
    }
}

#[test]
fn display_tile_matches_direct_transform() {
    let srgb = IccProfile::srgb();
    let scan = srgb_scan(600, 400);
    let r = Renderer::new(scan.clone(), big_cache());
    let doc = EditDoc::default();
    let (w, h, tiled) = assemble(&r, &doc, 0, &srgb);
    assert_eq!((w, h), (600, 400));

    // sRGB in, sRGB out: the source bytes, give or take the dither.
    let Samples::U8(source) = &scan.level0.samples else {
        panic!("an 8-bit fixture");
    };
    assert_eq!(tiled.len(), source.len());
    for (i, (&got, &want)) in tiled.iter().zip(source).enumerate() {
        assert!(got.abs_diff(want) <= 1, "sample {i}: {got} for {want}");
    }
    // And, on the Little CMS path, exactly what the conversion gives
    // without tiles. (The fast display path keeps within one step of it:
    // golden.rs, `fast_display_tiles_are_within_one_step`.)
    r.use_fast_display(false);
    let (_, _, tiled) = assemble(&r, &doc, 0, &srgb);
    assert_eq!(tiled, reference_rgb(&scan, &srgb, &srgb, 0).2);

    // The same for a conversion that changes every value: 16-bit Adobe RGB
    // shown on a Display P3 screen.
    let adobe = IccProfile::adobe_rgb();
    let p3 = IccProfile::display_p3();
    let scan = scan_of(700, 530, Depth::U16, Chan::Rgb, Some(&adobe));
    let r = Renderer::new(scan.clone(), big_cache());
    r.use_fast_display(false);
    let (w, h, tiled) = assemble(&r, &doc, 0, &p3);
    let (ref_w, ref_h, reference) = reference_rgb(&scan, &adobe, &p3, 0);
    assert_eq!((w, h), (ref_w, ref_h));
    assert!(tiled == reference, "tiled and untiled renders differ");
    assert_ne!(tiled, reference_rgb(&scan, &adobe, &adobe, 0).2);
}

#[test]
fn grey_scan_renders_neutral_rgb() {
    let scan = scan_of(600, 300, Depth::U16, Chan::Gray, None);
    let r = Renderer::new(scan.clone(), big_cache());
    assert_eq!(r.channels(), 1);
    let doc = EditDoc::default();
    let display = IccProfile::srgb();
    let mut distinct = std::collections::HashSet::new();
    for id in r.tiles_in(&doc, 0, 0, 0, 600, 300) {
        let tile = r.display_tile(&doc, id, &display).unwrap();
        assert_tile_shape(&tile);
        // Border included.
        for &[red, green, blue, alpha] in tile.rgba.as_chunks::<4>().0 {
            assert!(red.abs_diff(green) <= 1 && green.abs_diff(blue) <= 1);
            assert!(red.abs_diff(blue) <= 1);
            assert_eq!(alpha, 255);
            distinct.insert(green);
        }
    }
    assert!(distinct.len() > 100, "the picture is not flat");
    // No profile in the file: grey with gamma 2.2 is assumed. Exactly, on
    // the Little CMS path.
    r.use_fast_display(false);
    let (_, _, tiled) = assemble(&r, &doc, 0, &display);
    let reference = reference_rgb(&scan, &IccProfile::gray_gamma22(), &display, 0).2;
    assert!(tiled == reference, "tiled and untiled renders differ");
}

#[test]
fn rotation_does_not_recompute_working_tiles() {
    let cache = big_cache();
    let r = Renderer::new(srgb_scan(1100, 600), Arc::clone(&cache));
    let display = IccProfile::srgb();
    assemble(&r, &EditDoc::default(), 0, &display);
    let made = r.stats().working_tiles_made;
    assert_eq!(made, 6, "3 × 2 working tiles");
    let used = cache.bytes_used();
    assert_eq!(used, 1100 * 600 * 3 * 4);

    for turns in 1..=3 {
        assemble(&r, &turned(turns), 0, &display);
        assert_eq!(r.stats().working_tiles_made, made, "turns {turns}");
        assert_eq!(cache.bytes_used(), used);
    }

    // Another input profile is other working data: those are made anew.
    let doc = EditDoc {
        input_profile: pe_engine::InputProfileChoice::AdobeRgb,
        ..EditDoc::default()
    };
    assemble(&r, &doc, 0, &display);
    assert_eq!(r.stats().working_tiles_made, 2 * made);
}

#[test]
fn transforms_are_built_once() {
    let scan = scan_of(2560, 2048, Depth::U8, Chan::Gray, None);
    let cache = big_cache();
    let r = Renderer::new(scan, Arc::clone(&cache));
    // Little CMS's transforms are counted; the fast path has its own.
    r.use_fast_display(false);
    let doc = EditDoc::default();
    let display = IccProfile::srgb();
    let tiles = r.tiles_in(&doc, 0, 0, 0, 2560, 2048);
    assert_eq!(tiles.len(), 20);
    // From several threads at once, as the viewer does.
    thread::scope(|s| {
        for part in tiles.chunks(5) {
            let (r, doc, display) = (&r, &doc, &display);
            s.spawn(move || {
                for &id in part {
                    r.display_tile(doc, id, display).unwrap();
                }
            });
        }
    });
    assert_eq!(r.stats().transforms_built, 2);
    // Two threads that miss the same tile may both compute it (each tile's
    // border needs its neighbours), but only the first result is stored.
    assert!(r.stats().working_tiles_made >= 20);
    assert_eq!(cache.bytes_used(), 2560 * 2048 * 4);

    // Rows for an export use the transform that is already there.
    let mut rows = vec![0.0f32; 2560 * 4];
    r.working_rows(&doc, 0, 4, &mut rows).unwrap();
    assert_eq!(r.stats().transforms_built, 2);
    // A second screen is one more.
    r.display_tile(&doc, tiles[0], &IccProfile::display_p3())
        .unwrap();
    r.display_tile(&doc, tiles[1], &IccProfile::display_p3())
        .unwrap();
    assert_eq!(r.stats().transforms_built, 3);
}

#[test]
fn working_rows_bypass_the_cache() {
    let cache = big_cache();
    let r = Renderer::new(srgb_scan(600, 400), Arc::clone(&cache));
    let doc = EditDoc::default();
    r.working_tile(
        &doc,
        TileId {
            level: 0,
            tx: 1,
            ty: 0,
        },
    )
    .unwrap();
    let used = cache.bytes_used();
    assert_eq!(used, 88 * 400 * 3 * 4);
    let made = r.stats().working_tiles_made;

    let mut all = vec![0.0f32; 600 * 400 * 3];
    r.working_rows(&doc, 0, 400, &mut all).unwrap();
    assert_eq!(cache.bytes_used(), used);
    assert_eq!(r.stats().working_tiles_made, made);
    assert!(all.iter().any(|&v| v > 0.1), "the rows were filled");

    // Rows that do not exist, or a buffer of the wrong size: an error.
    assert!(
        r.working_rows(&doc, 399, 2, &mut all[..600 * 2 * 3])
            .is_err()
    );
    assert!(r.working_rows(&doc, 0, 2, &mut all[..600 * 3]).is_err());
    assert!(
        r.working_rows(&doc, u32::MAX, 2, &mut all[..600 * 2 * 3])
            .is_err()
    );
}

#[test]
fn rotated_display_tile_is_correct() {
    let srgb = IccProfile::srgb();
    let scan = srgb_scan(600, 400);
    let Samples::U8(source) = &scan.level0.samples else {
        panic!("an 8-bit fixture");
    };
    let r = Renderer::new(scan.clone(), big_cache());

    let doc = turned(1);
    assert_eq!(r.output_size(&doc, 0), (400, 600));
    let (w, h, tiled) = assemble(&r, &doc, 0, &srgb);
    assert_eq!((w, h), (400, 600));
    for y in 0..600u32 {
        for x in 0..400u32 {
            // Output (x, y) is source (y, 399 − x).
            let (sx, sy) = (y as usize, 399 - x as usize);
            let want = &source[(sy * 600 + sx) * 3..][..3];
            let got = &tiled[(y as usize * 400 + x as usize) * 3..][..3];
            for c in 0..3 {
                assert!(got[c].abs_diff(want[c]) <= 1, "({x}, {y}) channel {c}");
            }
        }
    }

    // Every rotation, against the untiled reference, exactly, on the
    // Little CMS path.
    r.use_fast_display(false);
    for turns in 0..4u8 {
        let (w, h, tiled) = assemble(&r, &turned(turns), 0, &srgb);
        let (ref_w, ref_h, reference) = reference_rgb(&scan, &srgb, &srgb, turns);
        assert_eq!((w, h), (ref_w, ref_h), "turns {turns}");
        assert!(
            tiled == reference,
            "turns {turns}: tiled and untiled differ"
        );
    }
    // A reduced level turns the same way.
    assert_eq!(r.output_size(&turned(1), 1), (200, 300));
    let (w, h, _) = assemble(&r, &turned(1), 1, &srgb);
    assert_eq!((w, h), (200, 300));
}

#[test]
fn working_rows_equal_tiles() {
    let scan = scan_of(
        700,
        600,
        Depth::U16,
        Chan::Rgb,
        Some(&IccProfile::adobe_rgb()),
    );
    let r = Renderer::new(scan, big_cache());
    for turns in [0u8, 1] {
        let doc = turned(turns);
        let (out_w, out_h) = r.output_size(&doc, 0);
        assert!(out_h >= 530);
        let row_len = out_w as usize * 3;
        let mut rows = vec![0.0f32; 30 * row_len];
        r.working_rows(&doc, 500, 30, &mut rows).unwrap();

        // The same rows from working tiles, which are in source orientation.
        let mut from_tiles = vec![0.0f32; 30 * row_len];
        for y in 500..530u32 {
            for x in 0..out_w {
                let (sx, sy) = source_xy(turns, x, y, 700, 600);
                let id = TileId {
                    level: 0,
                    tx: sx / TILE,
                    ty: sy / TILE,
                };
                let tile = r.working_tile(&doc, id).unwrap();
                let tile_w = (700 - id.tx * TILE).min(TILE);
                let at = ((sy % TILE) * tile_w + sx % TILE) as usize * 3;
                let to = ((y - 500) as usize * out_w as usize + x as usize) * 3;
                from_tiles[to..to + 3].copy_from_slice(&tile[at..at + 3]);
            }
        }
        assert!(rows == from_tiles, "turns {turns}: rows and tiles differ");
        assert!(rows.iter().any(|&v| v > 0.1));
    }
}

#[test]
fn tiles_from_old_reduced_levels_are_not_reused() {
    let cache = big_cache();
    let scan = srgb_scan(600, 400);
    let doc = EditDoc::default();
    let level1 = TileId {
        level: 1,
        tx: 0,
        ty: 0,
    };
    let level0 = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };

    let first = Renderer::new(scan.clone(), Arc::clone(&cache));
    first.working_tile(&doc, level1).unwrap();
    first.working_tile(&doc, level0).unwrap();
    assert_eq!(first.stats().working_tiles_made, 2);
    first.working_tile(&doc, level1).unwrap();
    assert_eq!(first.stats().working_tiles_made, 2, "both are cached");

    // The reduced levels are rebuilt for another profile.
    let mem = ScanMemory::new(64 * MIB);
    let grant = mem
        .reserve(reduced_bytes_needed(600, 400, 3, SampleDepth::U8).unwrap())
        .unwrap();
    let cancel = AtomicBool::new(false);
    let other = IccProfile::adobe_rgb();
    let rebuilt = build_reduced(
        &scan.level0,
        &Linearizer::from_profile(&other),
        other.hash(),
        grant,
        &progress(&cancel),
    )
    .unwrap();
    let swapped = scan.with_reduced(rebuilt);
    assert_eq!(swapped.id, scan.id);
    assert_ne!(swapped.reduced.built_for, scan.reduced.built_for);

    let second = Renderer::new(swapped, Arc::clone(&cache));
    second.working_tile(&doc, level1).unwrap();
    assert_eq!(
        second.stats().working_tiles_made,
        1,
        "a miss: the old level-1 tile is not served"
    );
    second.working_tile(&doc, level0).unwrap();
    assert_eq!(
        second.stats().working_tiles_made,
        1,
        "a hit: level 0 is the same pixels"
    );
    // The first renderer still finds its own level-1 tile.
    first.working_tile(&doc, level1).unwrap();
    assert_eq!(first.stats().working_tiles_made, 2);
}

/// A level made by hand: `value(x, y)` for every sample of every channel.
fn level_of(width: u32, height: u32, channels: u8, value: impl Fn(u32, u32) -> u8) -> Raster {
    let mem = ScanMemory::new(16 * MIB);
    let bytes = u64::from(width) * u64::from(height) * u64::from(channels);
    let mut grant = mem.reserve(bytes).unwrap();
    let mut raster = Raster::alloc(width, height, channels, SampleDepth::U8, &mut grant).unwrap();
    let mut pixels = Vec::with_capacity(bytes as usize);
    for y in 0..height {
        for x in 0..width {
            for _ in 0..channels {
                pixels.push(value(x, y));
            }
        }
    }
    raster.samples = Samples::U8(pixels);
    raster
}

#[test]
fn preview_is_small_and_oriented() {
    // Left half black, right half white.
    let halves = |x: u32, _y: u32| if x < 200 { 0 } else { 255 };
    let level = level_of(400, 300, 3, halves);
    let (w, h, rgb) = render_preview(
        &level,
        LevelAt::of_level0(&level),
        &IccProfile::srgb(),
        &turned(1),
        &Develop::build(&turned(1), level.channels),
        256,
    )
    .unwrap();
    assert_eq!((w, h), (192, 256));
    assert_eq!(rgb.len(), 192 * 256 * 3);
    // One clockwise turn: the left of the source is the top of the picture.
    let at = |x: usize, y: usize| {
        [
            rgb[(y * 192 + x) * 3],
            rgb[(y * 192 + x) * 3 + 1],
            rgb[(y * 192 + x) * 3 + 2],
        ]
    };
    for x in [0, 96, 191] {
        assert_eq!(at(x, 0), [0, 0, 0]);
        assert_eq!(at(x, 120), [0, 0, 0]);
        assert_eq!(at(x, 136), [255, 255, 255]);
        assert_eq!(at(x, 255), [255, 255, 255]);
    }

    // Not turned: 256 × 192, dark on the left.
    let (w, h, rgb) = render_preview(
        &level,
        LevelAt::of_level0(&level),
        &IccProfile::srgb(),
        &turned(0),
        &Develop::build(&turned(0), level.channels),
        256,
    )
    .unwrap();
    assert_eq!((w, h), (256, 192));
    assert_eq!(rgb[..3], [0, 0, 0]);
    assert_eq!(rgb[255 * 3..256 * 3], [255, 255, 255]);

    // Never enlarged, and then the pixels are the source's own.
    let small = level_of(40, 30, 3, |x, y| (x * 5 + y) as u8);
    let (w, h, rgb) = render_preview(
        &small,
        LevelAt::of_level0(&small),
        &IccProfile::srgb(),
        &turned(0),
        &Develop::build(&turned(0), small.channels),
        256,
    )
    .unwrap();
    assert_eq!((w, h), (40, 30));
    for y in 0..30u32 {
        for x in 0..40u32 {
            let got = rgb[((y * 40 + x) * 3) as usize];
            assert!(got.abs_diff((x * 5 + y) as u8) <= 1, "({x}, {y})");
        }
    }

    // A grey level gives neutral RGB.
    let grey = level_of(400, 300, 1, |x, y| ((x + y) % 256) as u8);
    let (w, h, rgb) = render_preview(
        &grey,
        LevelAt::of_level0(&grey),
        &IccProfile::gray_gamma22(),
        &turned(1),
        &Develop::build(&turned(1), grey.channels),
        256,
    )
    .unwrap();
    assert_eq!((w, h), (192, 256));
    assert_eq!(rgb.len(), 192 * 256 * 3);
    let mut distinct = std::collections::HashSet::new();
    for &[red, green, blue] in rgb.as_chunks::<3>().0 {
        assert!(red == green && green == blue, "{red} {green} {blue}");
        distinct.insert(red);
    }
    assert!(distinct.len() > 50, "the preview is not flat");

    // A profile of the wrong kind is refused.
    assert!(
        render_preview(
            &grey,
            LevelAt::of_level0(&grey),
            &IccProfile::srgb(),
            &turned(0),
            &Develop::build(&turned(0), grey.channels),
            256
        )
        .is_err()
    );
}

#[test]
fn wide_strip_tiles() {
    let scan = scan_of(23651, 64, Depth::U8, Chan::Rgb, None);
    let r = Renderer::new(scan, big_cache());
    let doc = EditDoc::default();
    let tiles = r.tiles_in(&doc, 0, 0, 0, 23651, 64);
    assert_eq!(tiles.len(), 47);
    assert!(tiles.iter().all(|id| id.ty == 0 && id.level == 0));
    let last = r
        .display_tile(&doc, tiles[46], &IccProfile::srgb())
        .unwrap();
    assert_eq!(last.id.tx, 46);
    assert_eq!((last.width, last.height), (99, 64));
    assert_tile_shape(&last);

    // Turned, the strip is 47 tiles down.
    let doc = turned(1);
    assert_eq!(r.output_size(&doc, 0), (64, 23651));
    let tiles = r.tiles_in(&doc, 0, 0, 0, 64, 23651);
    assert_eq!(tiles.len(), 47);
    let last = r
        .display_tile(&doc, tiles[46], &IccProfile::srgb())
        .unwrap();
    assert_eq!((last.width, last.height), (64, 99));
}

// ------------------------------------------------- tone (stage 2, Task 8)

fn with_tone(tone: Tone, quarter_turns: u8) -> EditDoc {
    EditDoc {
        tone,
        ..turned(quarter_turns)
    }
}

/// Some pixel whose channels are more than `by` apart.
fn has_colour(rgb: &[u8], by: u8) -> bool {
    rgb.as_chunks::<3>()
        .0
        .iter()
        .any(|&[r, g, b]| r.max(g).max(b) - r.min(g).min(b) > by)
}

#[test]
fn preview_shows_the_edited_look() {
    let scan = srgb_scan(300, 200);
    let r = Renderer::new(scan.clone(), big_cache());
    let doc = with_tone(colour_tone(), 1);
    let (input, _) = r.effective_input_profile(&doc).unwrap();
    let (w, h, toned) = render_preview(
        &scan.level0,
        LevelAt::of_level0(&scan.level0),
        &input,
        &doc,
        &Develop::build(&doc, scan.level0.channels),
        512,
    )
    .unwrap();
    let (_, _, plain) = render_preview(
        &scan.level0,
        LevelAt::of_level0(&scan.level0),
        &input,
        &turned(1),
        &Develop::build(&turned(1), scan.level0.channels),
        512,
    )
    .unwrap();
    assert!(toned != plain, "the preview ignores the tone");
    // Not made smaller, the preview is what the screen shows in sRGB, pixel
    // for pixel: the same tone, conversion and dither, on the screen's
    // Little CMS path (the preview never takes the fast one).
    r.use_fast_display(false);
    let (tw, th, tiled) = assemble(&r, &doc, 0, &IccProfile::srgb());
    assert_eq!((w, h), (tw, th));
    assert!(toned == tiled, "the preview and the screen differ");

    // A toned grey scan's preview is colour.
    let grey = scan_of(160, 120, Depth::U8, Chan::Gray, None);
    let r = Renderer::new(grey.clone(), big_cache());
    r.use_fast_display(false);
    let doc = with_tone(toned_tone(), 0);
    let (input, _) = r.effective_input_profile(&doc).unwrap();
    let (_, _, rgb) = render_preview(
        &grey.level0,
        LevelAt::of_level0(&grey.level0),
        &input,
        &doc,
        &Develop::build(&doc, grey.level0.channels),
        256,
    )
    .unwrap();
    assert!(has_colour(&rgb, 4), "the toned grey preview is grey");
    let (_, _, tiled) = assemble(&r, &doc, 0, &IccProfile::srgb());
    assert!(rgb == tiled, "the preview and the screen differ");
}

#[test]
fn a_tone_stage_is_built_only_when_the_tone_changes() {
    let scan = srgb_scan(600, 400);
    let r = Renderer::new(scan, big_cache());
    let srgb = IccProfile::srgb();
    let draw = |doc: &EditDoc| {
        for id in r.tiles_in(doc, 0, 0, 0, 600, 400) {
            r.display_tile(doc, id, &srgb).unwrap();
        }
    };
    let built = || r.stats().tone_stages_built;
    // No tone: no stage.
    draw(&EditDoc::default());
    assert_eq!(built(), 0);
    let a = with_tone(colour_tone(), 0);
    let mut b = a.clone();
    b.tone.levels.master.gamma = 1.5;
    let mut c = a.clone();
    c.tone.saturation.saturation = -40.0;
    // One per tone, however many tiles; the last two are kept (before and
    // after), the one used longest ago goes first.
    draw(&a);
    assert_eq!(built(), 1);
    draw(&b);
    draw(&a);
    draw(&b);
    assert_eq!(built(), 2);
    draw(&c);
    assert_eq!(built(), 3);
    draw(&b);
    assert_eq!(built(), 3);
    draw(&a);
    assert_eq!(built(), 4);
}

/// One renderer draws a photo whose channel count after tone changes (a
/// colour scan made black-and-white, a grey scan toned) exactly as a fresh
/// renderer does: the display transform is kept per channel count (A2).
#[test]
fn a_change_of_channels_after_tone_gets_its_own_display_transform() {
    let srgb = IccProfile::srgb();
    let cases = [
        (srgb_scan(300, 200), bw_tone()),
        (scan_of(300, 200, Depth::U8, Chan::Gray, None), toned_tone()),
    ];
    for (scan, tone) in cases {
        let one = Renderer::new(scan.clone(), big_cache());
        let plain = EditDoc::default();
        let toned = with_tone(tone, 0);
        let id = TileId {
            level: 0,
            tx: 0,
            ty: 0,
        };
        for doc in [&plain, &toned, &plain] {
            let fresh = Renderer::new(scan.clone(), big_cache());
            let want = fresh.display_tile(doc, id, &srgb).unwrap();
            let have = one.display_tile(doc, id, &srgb).unwrap();
            assert!(
                have == want,
                "channels {}: tiles differ",
                scan.level0.channels
            );
        }
    }
}

/// The stored preview tones before it averages, as export tones before it
/// resizes (decision 46): a picture of black and white columns made half
/// the size averages the toned black and white, not the grey between them.
#[test]
fn the_preview_tones_before_it_averages() {
    // Columns of sRGB black and white, one pixel wide: each preview pixel
    // is the average of two of each.
    let columns = |x: u32, _y: u32| if x.is_multiple_of(2) { 0 } else { 255 };
    let level = level_of(400, 300, 3, columns);
    let srgb = IccProfile::srgb();
    let mut tone = Tone::default();
    tone.levels.master.gamma = 3.0;
    let doc = with_tone(tone.clone(), 0);
    let (w, h, rgb) = render_preview(
        &level,
        LevelAt::of_level0(&level),
        &srgb,
        &doc,
        &Develop::build(&doc, level.channels),
        200,
    )
    .unwrap();
    assert_eq!((w, h), (200, 150));

    // Toned, then averaged in linear light, then sRGB.
    let stage = pe_engine::ToneStage::new(&tone, 3).unwrap();
    let to_working = ToWorking::new(&srgb, Ch::Rgb).unwrap();
    let to_srgb = FromWorking::new(&srgb, Ch::Rgb, Ch::Rgb).unwrap();
    let encode = |linear: [f32; 3]| {
        let mut out = [0.0f32; 3];
        to_srgb.apply(&linear, &mut out);
        out[1] * 255.0
    };
    let mut working = [0.0f32; 6];
    to_working.apply_u8(&[0, 0, 0, 255, 255, 255], &mut working);
    let mut toned = [0.0f32; 6];
    stage.apply(&working, &mut toned);
    let mean = |v: &[f32; 6]| [0, 1, 2].map(|c| (v[c] + v[c + 3]) / 2.0);
    let tone_first = encode(mean(&toned));
    let mut averaged_then_toned = [0.0f32; 3];
    stage.apply(&mean(&working), &mut averaged_then_toned);
    let tone_last = encode(averaged_then_toned);
    assert!(
        (tone_first - tone_last).abs() > 20.0,
        "the case can't tell the two apart: {tone_first} and {tone_last}"
    );
    for &[red, green, blue] in rgb.as_chunks::<3>().0 {
        for v in [red, green, blue] {
            assert!(
                (f32::from(v) - tone_first).abs() <= 1.0,
                "{v}: toned then averaged is {tone_first}, averaged then toned {tone_last}"
            );
        }
    }
}

/// Many tiles drawn at once with a new tone build its stage once: it is
/// built under the renderer's lock (A11). The tone has every curve at 16
/// points, the slowest stage to build, and there are six rounds, so a
/// build outside the lock is all but certain to be seen.
#[test]
fn many_tiles_drawn_at_once_build_the_stage_once() {
    let scan = srgb_scan(2048, 1024);
    let r = Renderer::new(scan, big_cache());
    let srgb = IccProfile::srgb();
    let mut tone = colour_tone();
    let points: Vec<[f32; 2]> = (0..16)
        .map(|i| {
            let x = i as f32 / 15.0;
            [x, (x + 0.03 * (x * 9.0).sin()).clamp(0.0, 1.0)]
        })
        .collect();
    for curve in [
        &mut tone.curves.master,
        &mut tone.curves.red,
        &mut tone.curves.green,
        &mut tone.curves.blue,
    ] {
        curve.points = points.clone();
    }
    let ids = r.tiles_in(&EditDoc::default(), 0, 0, 0, 2048, 1024);
    assert_eq!(ids.len(), 8);
    // Each round a new tone: every tile drawn at once, and many more
    // threads asking for the stage alone, all let go together.
    for round in 1..=6u64 {
        tone.saturation.saturation = round as f32;
        let doc = with_tone(tone.clone(), 0);
        let threads = 64;
        let start = Barrier::new(threads);
        thread::scope(|s| {
            for n in 0..threads {
                let (r, doc, srgb, start, ids) = (&r, &doc, &srgb, &start, &ids);
                s.spawn(move || {
                    start.wait();
                    match ids.get(n) {
                        Some(id) => drop(r.display_tile(doc, *id, srgb).unwrap()),
                        None => drop(r.tone_stage(&doc.tone).unwrap()),
                    }
                });
            }
        });
        assert_eq!(r.stats().tone_stages_built, round, "round {round}");
    }
}

/// A tile's rows are drawn in bands on whatever threads are free (Task 9
/// step 4): on one thread or on eight, toned or not, turned or not, grey or
/// colour, the tile is the same byte for byte.
#[test]
fn a_tile_drawn_on_many_threads_is_the_tile_drawn_on_one() {
    let pool = |threads| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
    };
    let (one, eight) = (pool(1), pool(8));
    let srgb = IccProfile::srgb();
    let cases = [
        (srgb_scan(1100, 700), with_tone(colour_tone(), 1)),
        (srgb_scan(1100, 700), turned(0)),
        (
            scan_of(700, 1100, Depth::U16, Chan::Gray, None),
            with_tone(toned_tone(), 3),
        ),
    ];
    for (scan, doc) in cases {
        let r = Renderer::new(scan, big_cache());
        for fast in [true, false] {
            r.use_fast_display(fast);
            let (w, h) = r.output_size(&doc, 0);
            for id in r.tiles_in(&doc, 0, 0, 0, w, h) {
                let a = one.install(|| r.display_tile(&doc, id, &srgb).unwrap());
                let b = eight.install(|| r.display_tile(&doc, id, &srgb).unwrap());
                assert_eq!(a, b, "{id:?}, fast {fast}");
            }
        }
    }
}

/// A display tile says which way its colours went to the screen, so the
/// worker needn't ask again after every tile (review M2): the fast path,
/// switched off, or refused and why; the stage is built once for all.
#[test]
fn a_tile_says_which_way_it_went_to_the_screen() {
    use pe_engine::ScreenPath;
    let r = Renderer::new(srgb_scan(600, 400), big_cache());
    let doc = with_tone(colour_tone(), 0);
    let id = r.tiles_in(&doc, 0, 0, 0, 600, 400)[0];
    let srgb = IccProfile::srgb();
    let (tile, path) = r.display_tile_and_path(&doc, id, &srgb).unwrap();
    assert_eq!(path, ScreenPath::Fast);
    assert_eq!(tile, r.display_tile(&doc, id, &srgb).unwrap());
    let lifted = pe_color::test_profiles::lifted_black();
    let (_, path) = r.display_tile_and_path(&doc, id, &lifted).unwrap();
    assert_eq!(path, ScreenPath::Refused(pe_color::Refusal::BlackNotZero));
    r.use_fast_display(false);
    let (_, path) = r.display_tile_and_path(&doc, id, &srgb).unwrap();
    assert_eq!(path, ScreenPath::SwitchedOff);
    assert_eq!(r.stats().tone_stages_built, 1);
}

// ------------------------------------------------------------ histogram

/// A scan loaded from a file holding exactly `samples` (row by row, 8 or
/// 16 bits), tagged with `icc`.
fn scan_holding(
    width: u32,
    height: u32,
    channels: pe_io::Channels,
    samples: Samples,
    icc: &IccProfile,
) -> Scan {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("known.tif");
    let depth = match &samples {
        Samples::U8(_) => SampleDepth::U8,
        Samples::U16(_) => SampleDepth::U16,
    };
    let opts = pe_io::TiffWriteOpts {
        width,
        height,
        channels,
        depth,
        lzw: false,
        icc: Some(icc.bytes().to_vec()),
        ppi: None,
        meta: None,
    };
    let mut writer =
        pe_io::TiffWriter::create(std::fs::File::create(&path).unwrap(), opts).unwrap();
    writer.write_rows(&samples).unwrap();
    writer.finish().unwrap();
    let mem = ScanMemory::new(512 * MIB);
    load(&path, &mem, &Linearizer::identity()).unwrap()
}

/// An 8-bit sRGB scan of `width` × `height` whose pixel (x, y) is
/// `colour(x, y)`.
fn srgb_holding(width: u32, height: u32, colour: impl Fn(u32, u32) -> [u8; 3]) -> Scan {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&colour(x, y));
        }
    }
    scan_holding(
        width,
        height,
        pe_io::Channels::Rgb,
        Samples::U8(pixels),
        &IccProfile::srgb(),
    )
}

/// Every bin set adds up to the pixels counted.
fn assert_bins_add_up(h: &pe_engine::Histogram) {
    for (name, bins) in [
        ("red", &h.red),
        ("green", &h.green),
        ("blue", &h.blue),
        ("luma", &h.luma),
    ] {
        let sum: u64 = bins.iter().map(|&n| u64::from(n)).sum();
        assert_eq!(sum, h.pixels, "{name}");
    }
}

/// The reference: level 0 whole, through the input profile and the tone
/// stage in one piece, binned the plain way (`encode`, then round), luma
/// from the linear values, clipping by the margin written out here.
fn reference_histogram(scan: &Scan, input: &IccProfile, tone: &Tone) -> pe_engine::Histogram {
    let level = &scan.level0;
    let n = usize::from(level.channels);
    let ch = if n == 1 { Ch::Gray } else { Ch::Rgb };
    let to_working = ToWorking::new(input, ch).unwrap();
    let count = level.width as usize * level.height as usize;
    let mut working = vec![0.0f32; count * n];
    match &level.samples {
        Samples::U8(s) => to_working.apply_u8(s, &mut working),
        Samples::U16(s) => to_working.apply_u16(s, &mut working),
    }
    let (out, out_n) = match pe_engine::ToneStage::new(tone, level.channels) {
        Some(stage) => {
            let out_n = usize::from(stage.out_channels());
            let mut out = vec![0.0f32; count * out_n];
            stage.apply(&working, &mut out);
            (out, out_n)
        }
        None => (working, n),
    };
    let bin = |v: f32| (pe_engine::encode::encode(v).clamp(0.0, 1.0) * 255.0).round() as usize;
    let m = 0.5 / 65535.0;
    let mut h = pe_engine::Histogram::empty();
    for px in out.chunks_exact(out_n) {
        let (r, g, b, y) = match px {
            [v] => (*v, *v, *v, *v),
            [r, g, b] => (*r, *g, *b, pe_engine::colour::luminance_f32([*r, *g, *b])),
            _ => unreachable!(),
        };
        h.red[bin(r)] += 1;
        h.green[bin(g)] += 1;
        h.blue[bin(b)] += 1;
        h.luma[bin(y)] += 1;
        h.pixels += 1;
        if px.iter().any(|&v| v <= m) {
            h.clipped_shadows += 1;
        }
        if px.iter().any(|&v| v >= 1.0 - m) {
            h.clipped_highlights += 1;
        }
    }
    h
}

#[test]
fn histogram_counts_every_pixel_once() {
    // Several tiles each way, not square, so a turn changes the grid.
    let r = Renderer::new(srgb_scan(1100, 700), big_cache());
    let doc = with_tone(colour_tone(), 0);
    for level in [0, 1, 2] {
        let (w, h) = r.output_size(&doc, level);
        let made = r.histogram(&doc, level).unwrap();
        assert_eq!(made.pixels, u64::from(w) * u64::from(h), "level {level}");
        assert_bins_add_up(&made);
        // Turned, the same pixels are counted, once each.
        for turns in [1, 2, 3] {
            let turned = with_tone(colour_tone(), turns);
            assert_eq!(r.histogram(&turned, level).unwrap(), made, "{turns} turns");
        }
    }
    // A level the scan doesn't have.
    assert!(matches!(r.histogram(&doc, 9), Err(EngineError::OutOfRange)));
}

#[test]
fn histogram_of_known_values() {
    // Three colours in bands, over four tiles.
    let colours = [[200u8, 40, 90], [30, 160, 220], [128, 128, 128]];
    let (w, h) = (600u32, 520u32);
    let scan = srgb_holding(w, h, |x, _| colours[(x / 200) as usize]);
    let r = Renderer::new(scan.clone(), big_cache());
    let made = r.histogram(&EditDoc::default(), 0).unwrap();

    // Where `encode` puts each colour's working values.
    let to_working = ToWorking::new(&IccProfile::srgb(), Ch::Rgb).unwrap();
    let bin = |v: f32| (pe_engine::encode::encode(v).clamp(0.0, 1.0) * 255.0).round() as usize;
    let mut expected = pe_engine::Histogram::empty();
    for colour in colours {
        let mut linear = [0.0f32; 3];
        to_working.apply_u8(&colour, &mut linear);
        let n = 200 * h;
        expected.red[bin(linear[0])] += n;
        expected.green[bin(linear[1])] += n;
        expected.blue[bin(linear[2])] += n;
        expected.luma[bin(pe_engine::colour::luminance_f32(linear))] += n;
    }
    expected.pixels = u64::from(w * h);
    assert_eq!(made, expected);
    // And the whole image in one piece agrees, with a tone.
    let doc = with_tone(colour_tone(), 0);
    assert_eq!(
        r.histogram(&doc, 0).unwrap(),
        reference_histogram(&scan, &IccProfile::srgb(), &doc.tone)
    );
}

#[test]
fn histogram_follows_tone() {
    let scan = srgb_scan(600, 400);
    let r = Renderer::new(scan.clone(), big_cache());
    let mut tone = Tone::default();
    tone.levels.master.in_white = 0.5;
    let doc = with_tone(tone, 0);
    let made = r.histogram(&doc, 0).unwrap();
    assert_eq!(
        made,
        reference_histogram(&scan, &IccProfile::srgb(), &doc.tone)
    );

    // Before the tone: each channel's perceptual value. Those clearly at
    // or above 0.5 land in bin 255 after it, and their pixels are
    // clipped; those clearly below don't make a pixel clipped.
    let level = &scan.level0;
    let to_working = ToWorking::new(&IccProfile::srgb(), Ch::Rgb).unwrap();
    let Samples::U8(s) = &level.samples else {
        unreachable!()
    };
    let mut working = vec![0.0f32; s.len()];
    to_working.apply_u8(s, &mut working);
    let mut at_or_above = [0u32; 3];
    let (mut surely, mut maybe) = (0u64, 0u64);
    for px in working.as_chunks::<3>().0 {
        let p = px.map(pe_engine::encode::encode);
        for (count, v) in at_or_above.iter_mut().zip(p) {
            if v >= 0.5 {
                *count += 1;
            }
        }
        if p.iter().any(|&v| v >= 0.5 + 1e-4) {
            surely += 1;
        }
        if p.iter().any(|&v| v >= 0.5 - 1e-4) {
            maybe += 1;
        }
    }
    assert!(surely > 1000, "the test needs bright pixels: {surely}");
    assert!(made.red[255] >= at_or_above[0]);
    assert!(made.green[255] >= at_or_above[1]);
    assert!(made.blue[255] >= at_or_above[2]);
    assert!(
        (surely..=maybe).contains(&made.clipped_highlights),
        "{} clipped, {surely}..={maybe} expected",
        made.clipped_highlights
    );
    // Without the tone, far fewer.
    let plain = r.histogram(&EditDoc::default(), 0).unwrap();
    assert!(plain.clipped_highlights < made.clipped_highlights / 4);
}

/// The Levels panel's graph (Ste, 17 November, open item C10): the picture
/// going into Levels, as Photoshop shows it, so it stays put under the
/// handles. Balance comes before Levels and changes it; Levels and
/// everything after it (Curves, saturation, black-and-white, toning) and
/// the turn don't.
#[test]
fn the_levels_input_histogram_is_the_picture_before_levels() {
    let r = Renderer::new(srgb_scan(600, 400), big_cache());
    let level = 0;

    // Nothing set: both are the plain picture.
    let plain = r.histograms(&EditDoc::default(), level).unwrap();
    assert_eq!(plain.levels_input, plain.picture);
    assert_eq!(
        plain.picture,
        r.histogram(&EditDoc::default(), level).unwrap()
    );

    // Balance alone: its picture is what goes into Levels.
    let balance_only = Tone {
        balance: colour_tone().balance,
        ..Tone::default()
    };
    let balanced = r.histograms(&with_tone(balance_only, 0), level).unwrap();
    assert_eq!(balanced.levels_input, balanced.picture);
    assert_ne!(balanced.levels_input, plain.levels_input, "balance counts");

    // Levels, Curves and saturation on top, and turned: the same input,
    // another picture (the one `histogram` gives).
    for turns in [0, 1] {
        let doc = with_tone(colour_tone(), turns);
        let made = r.histograms(&doc, level).unwrap();
        assert_eq!(made.levels_input, balanced.levels_input, "{turns} turns");
        assert_eq!(made.picture, r.histogram(&doc, level).unwrap());
        assert_ne!(made.picture, made.levels_input);
    }

    // Black-and-white and toning come after Levels: the input is still the
    // colour picture, three channels apart.
    for tone in [bw_tone(), toned_tone()] {
        let made = r.histograms(&with_tone(tone, 0), level).unwrap();
        assert_eq!(made.levels_input, plain.levels_input);
        assert_ne!(made.levels_input.red, made.levels_input.blue);
    }
}

#[test]
fn a_grey_scans_levels_input_histogram_ignores_levels() {
    let grey = Renderer::new(scan_of(600, 300, Depth::U16, Chan::Gray, None), big_cache());
    let plain = grey.histograms(&EditDoc::default(), 0).unwrap();
    for tone in [colour_tone(), toned_tone()] {
        let made = grey.histograms(&with_tone(tone, 0), 0).unwrap();
        assert_eq!(made.levels_input, plain.picture);
        assert_ne!(made.picture, plain.picture);
    }
}

/// When two documents give the same Levels input: what the session uses to
/// keep the Levels graph at full strength through a Levels drag.
#[test]
fn documents_with_the_same_levels_input() {
    let base = with_tone(colour_tone(), 0);
    let same = |change: &dyn Fn(&mut EditDoc)| {
        let mut other = base.clone();
        change(&mut other);
        base.same_levels_input(&other)
    };
    assert!(same(&|_| {}));
    assert!(same(&|d| d.tone.levels.master.gamma = 2.0));
    assert!(same(&|d| d.tone.levels.red.in_white = 0.5));
    assert!(same(&|d| d.tone.levels.on = false));
    assert!(same(
        &|d| d.tone.curves.master.points = vec![[0.0, 0.1], [1.0, 1.0]]
    ));
    assert!(same(&|d| d.tone.saturation.saturation = -40.0));
    assert!(same(&|d| d.tone.bw.on = true));
    // A turn doesn't change what is counted (the histogram takes the
    // tiles as the scan lies).
    assert!(same(&|d| d.geometry = turned(1).geometry));
    assert!(!same(&|d| d.tone = toned_tone()), "another balance");
    assert!(!same(&|d| d.tone.balance.temperature = 0.0));
    assert!(!same(&|d| d.tone.balance.on = !d.tone.balance.on));
    assert!(!same(
        &|d| d.input_profile = pe_engine::InputProfileChoice::AdobeRgb
    ));
    assert!(!same(&|d| d.film.film = pe_engine::FilmKind::Slide));
}

/// The Curves panel's graph (Task 13): the picture going into Curves, which
/// is the picture after balance and Levels. Curves, saturation,
/// black-and-white and toning come after it and don't change it.
#[test]
fn the_curves_input_histogram_is_the_picture_after_levels() {
    let r = Renderer::new(srgb_scan(600, 400), big_cache());
    let level = 0;

    // Nothing set: both inputs are the plain picture.
    let plain = r.histograms(&EditDoc::default(), level).unwrap();
    assert_eq!(plain.curves_input, plain.picture);
    assert_eq!(plain.curves_input, plain.levels_input);

    // Balance and Levels alone: their picture is what goes into Curves.
    let mut upto_curves = colour_tone();
    upto_curves.curves = Default::default();
    upto_curves.saturation = Default::default();
    let expected = r
        .histograms(&with_tone(upto_curves.clone(), 0), level)
        .unwrap();
    assert_eq!(expected.curves_input, expected.picture);
    assert_ne!(
        expected.curves_input, expected.levels_input,
        "Levels counts"
    );

    // Curves, saturation, black-and-white, toning, and a turn on top:
    // the same input.
    for turns in [0, 1] {
        let made = r
            .histograms(&with_tone(colour_tone(), turns), level)
            .unwrap();
        assert_eq!(made.curves_input, expected.curves_input, "{turns} turns");
        assert_ne!(made.picture, made.curves_input);
    }
    let mut bw = upto_curves.clone();
    bw.bw = bw_tone().bw;
    let made = r.histograms(&with_tone(bw, 0), level).unwrap();
    assert_eq!(made.curves_input, expected.curves_input);
    assert_ne!(made.curves_input.red, made.curves_input.blue);

    // Levels switched off, or at its defaults: Levels' input is Curves'.
    let mut off = upto_curves.clone();
    off.levels.on = false;
    let made = r.histograms(&with_tone(off, 0), level).unwrap();
    assert_eq!(made.curves_input, made.levels_input);
}

/// The picture going into Curves, made on the way through the stage, is bit
/// for bit what a stage with balance and Levels alone gives (the way it was
/// first made), for colour and grey, and the stage's own output is the same
/// as `apply`'s.
#[test]
fn the_curves_input_made_on_the_way_is_a_levels_only_stage_bit_for_bit() {
    use pe_engine::ToneStage;
    let full = colour_tone();
    let mut upto = full.clone();
    upto.curves = Default::default();
    upto.saturation = Default::default();
    for channels in [3u8, 1u8] {
        let stage = ToneStage::new(&full, channels).unwrap();
        let levels_only = ToneStage::new(&upto, channels).unwrap();
        let n = usize::from(channels);
        let pixels: Vec<f32> = (0..4000 * n)
            .map(|i| {
                let t = (i as f32 * 0.6180339).fract();
                // Mostly in range, some below black and above white.
                -0.05 + 1.15 * t
            })
            .collect();
        let count = pixels.len() / n;
        let outs = usize::from(stage.out_channels());
        let mut out = vec![0.0; count * outs];
        let mut into_curves = vec![0.0; pixels.len()];
        stage.apply_with_curves_input(&pixels, &mut out, &mut into_curves);
        let mut plain = vec![0.0; count * outs];
        stage.apply(&pixels, &mut plain);
        assert_eq!(
            out.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            plain.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "{channels} channels: the output is apply's"
        );
        let mut two_stage = vec![0.0; pixels.len()];
        levels_only.apply(&pixels, &mut two_stage);
        assert_eq!(
            into_curves.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            two_stage.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "{channels} channels: the picture going into Curves"
        );
    }
}

/// Identity (and a document whose Levels does nothing) costs nothing extra:
/// no stage is built for the Curves input, which is the Levels input.
#[test]
fn the_curves_input_costs_nothing_extra_unless_levels_does_something() {
    let r = Renderer::new(srgb_scan(300, 200), big_cache());
    r.histograms(&EditDoc::default(), 0).unwrap();
    assert_eq!(r.stats().tone_stages_built, 0, "identity builds no stage");
    // Curves alone: the one stage for the picture, none for the input.
    let mut tone = Tone::default();
    tone.curves.master.points = vec![[0.0, 0.1], [1.0, 1.0]];
    r.histograms(&with_tone(tone, 0), 0).unwrap();
    assert_eq!(r.stats().tone_stages_built, 1);
    // Levels with nothing after it: the picture is the Curves input, still
    // one stage.
    let mut levels_only = Tone::default();
    levels_only.levels.master.gamma = 1.5;
    r.histograms(&with_tone(levels_only, 0), 0).unwrap();
    assert_eq!(r.stats().tone_stages_built, 2);
}

#[test]
fn a_grey_scans_curves_input_histogram_is_after_levels() {
    let grey = Renderer::new(scan_of(600, 300, Depth::U16, Chan::Gray, None), big_cache());
    let mut tone = Tone::default();
    tone.levels.master.gamma = 1.8;
    let levels_only = grey.histograms(&with_tone(tone.clone(), 0), 0).unwrap();
    assert_eq!(levels_only.curves_input, levels_only.picture);
    tone.curves.master.points = vec![[0.0, 0.2], [1.0, 0.9]];
    let made = grey.histograms(&with_tone(tone, 0), 0).unwrap();
    assert_eq!(made.curves_input, levels_only.curves_input);
    assert_ne!(made.picture, made.curves_input);
}

/// When two documents give the same Curves input: balance and Levels.
#[test]
fn documents_with_the_same_curves_input() {
    let base = with_tone(colour_tone(), 0);
    let same = |change: &dyn Fn(&mut EditDoc)| {
        let mut other = base.clone();
        change(&mut other);
        base.same_curves_input(&other)
    };
    assert!(same(&|_| {}));
    assert!(same(
        &|d| d.tone.curves.master.points = vec![[0.0, 0.1], [1.0, 1.0]]
    ));
    assert!(same(&|d| d.tone.curves.on = false));
    assert!(same(&|d| d.tone.saturation.saturation = -40.0));
    assert!(same(&|d| d.tone.bw.on = true));
    assert!(same(&|d| d.geometry = turned(1).geometry));
    assert!(!same(&|d| d.tone.levels.master.gamma = 2.0));
    assert!(!same(&|d| d.tone.levels.red.in_white = 0.5));
    assert!(!same(&|d| d.tone.levels.on = false));
    assert!(!same(&|d| d.tone.balance.temperature = 0.0));
}

#[test]
fn white_and_black_count_as_clipped_steadily() {
    // Thirds: white, black and a middle grey, in 8 and in 16 bits, sRGB.
    let (w, h) = (600u32, 300u32);
    let third = |x: u32| (x / 200) as usize;
    let u8_scan = srgb_holding(w, h, |x, _| [[255u8; 3], [0; 3], [128; 3]][third(x)]);
    let mut wide = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            wide.extend_from_slice(&[[65535u16; 3], [0; 3], [32896; 3]][third(x)]);
        }
    }
    let u16_scan = scan_holding(
        w,
        h,
        pe_io::Channels::Rgb,
        Samples::U16(wide),
        &IccProfile::srgb(),
    );
    for scan in [u8_scan, u16_scan] {
        for _ in 0..3 {
            // A new renderer and cache each time: nothing is remembered.
            let r = Renderer::new(scan.clone(), big_cache());
            for (level, side) in [(0u8, 1u32), (1, 2)] {
                let made = r.histogram(&EditDoc::default(), level).unwrap();
                let third = u64::from(w / 3 / side) * u64::from(h / side);
                assert_eq!(made.clipped_highlights, third, "level {level}");
                assert_eq!(made.clipped_shadows, third, "level {level}");
                for bins in [&made.red, &made.green, &made.blue, &made.luma] {
                    assert_eq!(u64::from(bins[255]), third, "level {level}");
                    assert_eq!(u64::from(bins[0]), third, "level {level}");
                }
            }
        }
    }
}

#[test]
fn histogram_of_a_tiny_scan() {
    let one = Renderer::new(srgb_holding(1, 1, |_, _| [10, 200, 30]), big_cache());
    let made = one.histogram(&EditDoc::default(), 0).unwrap();
    assert_eq!(made.pixels, 1);
    assert_bins_add_up(&made);
    let line = Renderer::new(srgb_scan(1, 600), big_cache());
    assert_eq!(line.channels(), 3);
    for turns in [0, 1] {
        let doc = with_tone(colour_tone(), turns);
        for level in [0, 1] {
            let (w, h) = line.output_size(&doc, level);
            let made = line.histogram(&doc, level).unwrap();
            assert_eq!(made.pixels, u64::from(w) * u64::from(h));
            assert_bins_add_up(&made);
        }
    }
}

/// The quicker binning gives exactly what `encode` and rounding give, for
/// every value: a dense sweep of 0..=1, a few steps either side of every
/// edge between bins, and values outside 0..=1.
#[test]
fn quick_binning_agrees_with_encode_and_round() {
    let plain = |v: f32| (pe_engine::encode::encode(v).clamp(0.0, 1.0) * 255.0).round() as usize;
    assert_eq!(pe_engine::plain_bin(0.2), plain(0.2));
    let one = 1.0f32.to_bits();
    let mut edges = 0;
    let mut last = 0;
    for bits in (0..=one).step_by(997).chain([one]) {
        let v = f32::from_bits(bits);
        let b = pe_engine::bin_of(v);
        assert_eq!(b, plain(v), "{v:e}");
        assert_eq!(pe_engine::plain_bin(v), b, "{v:e}");
        if b != last {
            // Every step around the edge just crossed.
            let (mut lo, mut hi) = (bits - 997, bits);
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                match plain(f32::from_bits(mid)) == last {
                    true => lo = mid,
                    false => hi = mid,
                }
            }
            for near in hi.saturating_sub(8)..=hi + 8 {
                let v = f32::from_bits(near);
                assert_eq!(pe_engine::bin_of(v), plain(v), "{v:e}");
            }
            edges += 1;
            last = b;
        }
    }
    assert_eq!(last, 255);
    assert!(edges >= 200, "{edges} edges seen");
    for v in [
        -1.0,
        -0.0,
        -1e-30,
        1.0 + f32::EPSILON,
        2.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ] {
        assert_eq!(pe_engine::bin_of(v), plain(v), "{v:e}");
    }
}

/// The rule the histogram and the clipping overlay share (A12).
#[test]
fn the_clipping_rule_has_half_a_16_bit_step_of_margin() {
    use pe_engine::{CLIP_MARGIN, Clipped, clipped};
    assert_eq!(CLIP_MARGIN, 0.5 / 65535.0);
    let none = Clipped::default();
    let shadows = Clipped {
        shadows: true,
        highlights: false,
    };
    let highlights = Clipped {
        shadows: false,
        highlights: true,
    };
    assert_eq!(clipped(&[0.5, 0.5, 0.5]), none);
    assert_eq!(clipped(&[0.0, 0.5, 0.5]), shadows);
    assert_eq!(clipped(&[0.5, CLIP_MARGIN, 0.5]), shadows);
    assert_eq!(clipped(&[0.5, -0.2, 0.5]), shadows);
    assert_eq!(clipped(&[0.5, 0.5, 2.0 * CLIP_MARGIN]), none);
    assert_eq!(clipped(&[0.5, 0.5, 1.0]), highlights);
    assert_eq!(clipped(&[0.5, 0.5, 1.0 - CLIP_MARGIN]), highlights);
    assert_eq!(clipped(&[0.5, 0.5, 1.0 - 2.0 * CLIP_MARGIN]), none);
    assert_eq!(clipped(&[1.3]), highlights);
    // One pixel can be both.
    assert_eq!(
        clipped(&[0.0, 1.0, 0.5]),
        Clipped {
            shadows: true,
            highlights: true
        }
    );
}

/// A colour that would clip only when written to sRGB is not counted
/// (call C9): clipping is judged on the working colours.
#[test]
fn a_colour_outside_srgb_is_not_counted_as_clipped() {
    // A deep ProPhoto red, far outside sRGB.
    let prophoto = IccProfile::prophoto();
    let pixels: Vec<u8> = [230u8, 20, 20].repeat(64 * 64);
    let scan = scan_holding(64, 64, pe_io::Channels::Rgb, Samples::U8(pixels), &prophoto);
    let r = Renderer::new(scan, big_cache());
    let made = r.histogram(&EditDoc::default(), 0).unwrap();
    assert_eq!(made.pixels, 64 * 64);
    assert_eq!((made.clipped_shadows, made.clipped_highlights), (0, 0));
}

/// A grey scan has one set of bins, given four times, unless it is toned,
/// when the channels differ (A14). So does a colour scan made black and
/// white.
#[test]
fn a_grey_scan_has_four_equal_sets_of_bins_unless_toned() {
    let grey = Renderer::new(scan_of(600, 300, Depth::U16, Chan::Gray, None), big_cache());
    let plain = grey.histogram(&EditDoc::default(), 0).unwrap();
    assert_eq!(plain.red, plain.luma);
    assert_eq!(plain.green, plain.luma);
    assert_eq!(plain.blue, plain.luma);
    assert!(plain.luma.iter().filter(|&&n| n > 0).count() > 100);

    let toned = grey.histogram(&with_tone(toned_tone(), 0), 0).unwrap();
    assert_bins_add_up(&toned);
    assert_ne!(toned.red, toned.blue);
    assert_ne!(toned.red, toned.luma);

    let colour = Renderer::new(srgb_scan(600, 300), big_cache());
    let bw = colour.histogram(&with_tone(bw_tone(), 0), 0).unwrap();
    assert_eq!(bw.red, bw.luma);
    assert_eq!(bw.blue, bw.luma);
    let in_colour = colour.histogram(&EditDoc::default(), 0).unwrap();
    assert_ne!(in_colour.red, in_colour.blue);
}

// ------------------------------------- samples and the overlay (Task 12)

use pe_engine::{Overlay, ToneStage, ToneTrace};

/// A pixel's perceptual value, the plain way: `encode_f64`.
fn enc(v: f32) -> f32 {
    pe_engine::encode::encode_f64(f64::from(v)) as f32
}

/// The linear working values of one sRGB pixel.
fn linear_of(colour: [u8; 3]) -> [f32; 3] {
    let to_working = ToWorking::new(&IccProfile::srgb(), Ch::Rgb).unwrap();
    let mut linear = [0.0f32; 3];
    to_working.apply_u8(&colour, &mut linear);
    linear
}

fn mean(pixels: &[[f32; 3]]) -> [f32; 3] {
    let mut sum = [0.0f64; 3];
    for px in pixels {
        for (s, v) in sum.iter_mut().zip(px) {
            *s += f64::from(*v);
        }
    }
    sum.map(|s| (s / pixels.len() as f64) as f32)
}

fn assert_near(a: [f32; 3], b: [f32; 3], by: f32, what: &str) {
    for c in 0..3 {
        assert!((a[c] - b[c]).abs() <= by, "{what}: {a:?} vs {b:?}");
    }
}

/// What `sample` should give for linear working values `avg` under `tone`.
fn traced(tone: &Tone, channels: u8, avg: [f32; 3]) -> ToneTrace {
    match ToneStage::new(tone, channels) {
        Some(stage) => stage.trace(&avg[..usize::from(channels)]),
        None => {
            let e = avg.map(enc);
            ToneTrace {
                levels_in: e,
                levels_in_exact: avg.map(|v| pe_engine::encode::encode_f64(f64::from(v))),
                curves_in: e,
                curves_in_exact: avg.map(|v| pe_engine::encode::encode_f64(f64::from(v))),
                out: e,
            }
        }
    }
}

/// A 20 × 20 scan whose left ten columns are `a` and right ten are `b`.
fn two_halves(a: [u8; 3], b: [u8; 3]) -> Scan {
    srgb_holding(20, 20, |x, _| if x < 10 { a } else { b })
}

#[test]
fn sample_averages_the_square() {
    let (a, b) = ([200u8, 40, 90], [30u8, 160, 220]);
    let r = Renderer::new(two_halves(a, b), big_cache());
    // Radius 2 at (10, 10): columns 8 to 12, two of `a` and three of `b`.
    let avg = mean(&[
        linear_of(a),
        linear_of(a),
        linear_of(b),
        linear_of(b),
        linear_of(b),
    ]);
    for tone in [Tone::default(), colour_tone()] {
        let doc = with_tone(tone.clone(), 0);
        let got = r.sample(&doc, 0, 10, 10, 2).unwrap();
        let want = traced(&tone, 3, avg);
        assert_near(got.levels_in, want.levels_in, 1e-5, "levels_in");
        assert_near(got.curves_in, want.curves_in, 1e-5, "curves_in");
        assert_near(got.out, want.out, 1e-5, "out");
    }
    // Radius 0 is the one pixel.
    let doc = EditDoc::default();
    let one = r.sample(&doc, 0, 3, 3, 0).unwrap();
    assert_near(one.levels_in, linear_of(a).map(enc), 1e-5, "one pixel");
    // A level the scan doesn't have.
    assert!(matches!(
        r.sample(&doc, 9, 0, 0, 2),
        Err(EngineError::OutOfRange)
    ));
}

#[test]
fn sample_at_the_edge_uses_what_exists() {
    let colour = |x: u32, y: u32| [(x * 11) as u8, (y * 9) as u8, 60 + (x + y) as u8];
    let r = Renderer::new(srgb_holding(20, 20, colour), big_cache());
    let doc = EditDoc::default();
    // The corner: a 3 × 3 square is all there is of the 5 × 5.
    let corner: Vec<[f32; 3]> = (0..3)
        .flat_map(|y| (0..3).map(move |x| (x, y)))
        .map(|(x, y)| linear_of(colour(x, y)))
        .collect();
    let got = r.sample(&doc, 0, 0, 0, 2).unwrap();
    assert_near(got.levels_in, mean(&corner).map(enc), 1e-5, "corner");
    // A side: 3 wide, 5 high.
    let side: Vec<[f32; 3]> = (0..5)
        .flat_map(|y| (17..20).map(move |x| (x, y)))
        .map(|(x, y)| linear_of(colour(x, y)))
        .collect();
    let got = r.sample(&doc, 0, 19, 2, 2).unwrap();
    assert_near(got.levels_in, mean(&side).map(enc), 1e-5, "side");
    // A point off the picture is taken as the nearest on it.
    let far = r.sample(&doc, 0, 500, 700, 2).unwrap();
    let last = r.sample(&doc, 0, 19, 19, 2).unwrap();
    assert_eq!(far, last);
    // A one-pixel scan.
    let tiny = Renderer::new(srgb_holding(1, 1, |_, _| [90, 120, 150]), big_cache());
    let got = tiny.sample(&doc, 0, 0, 0, 2).unwrap();
    assert_near(
        got.levels_in,
        linear_of([90, 120, 150]).map(enc),
        1e-5,
        "1 × 1",
    );
}

#[test]
fn sample_follows_turns() {
    // Every pixel different, in a scan that is not square.
    let (w, h) = (30u32, 18u32);
    let colour = |x: u32, y: u32| [(x * 8) as u8, (y * 13) as u8, (x * 3 + y * 5) as u8];
    let r = Renderer::new(srgb_holding(w, h, colour), big_cache());
    for turns in 0..4u8 {
        let doc = turned(turns);
        let (ow, oh) = turned_size(turns, w, h);
        for (x, y) in [(0, 0), (ow - 1, 0), (0, oh - 1), (ow - 1, oh - 1), (5, 7)] {
            let (sx, sy) = source_xy(turns, x, y, w, h);
            let got = r.sample(&doc, 0, x, y, 0).unwrap();
            let want = linear_of(colour(sx, sy)).map(enc);
            assert_near(
                got.levels_in,
                want,
                1e-5,
                &format!("{turns} turns at {x},{y}"),
            );
        }
    }
}

#[test]
fn a_grey_scan_is_sampled_as_one_value_in_three_places() {
    let r = Renderer::new(scan_of(300, 200, Depth::U8, Chan::Gray, None), big_cache());
    let mut tone = Tone::default();
    tone.levels.master.gamma = 1.4;
    let doc = with_tone(tone, 0);
    let t = r.sample(&doc, 0, 100, 100, 2).unwrap();
    assert_eq!(t.levels_in[0], t.levels_in[1]);
    assert_eq!(t.levels_in[0], t.levels_in[2]);
    assert!(t.levels_in[0].is_finite() && t.out[0].is_finite());
    // Untoned, too.
    let t = r.sample(&EditDoc::default(), 0, 100, 100, 2).unwrap();
    assert_eq!(t.levels_in[0], t.levels_in[2]);
    assert!(t.levels_in[0].is_finite());
}

/// The bytes of tile (0, 0) with and without the overlay.
fn tiles_with_and_without(r: &Renderer, doc: &EditDoc) -> (DisplayTile, DisplayTile) {
    let id = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };
    let plain = r.display_tile(doc, id, &IccProfile::srgb()).unwrap();
    let marked = r
        .display_tile_with(doc, id, &IccProfile::srgb(), Overlay { clipping: true })
        .unwrap();
    (plain, marked)
}

#[test]
fn clipping_overlay_marks_only_clipped_pixels() {
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    let doc = EditDoc::default();
    let id = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };

    // Nothing clipped: the tile is the same as without the overlay, and
    // the default overlay is off.
    let mid = Renderer::new(
        srgb_holding(64, 48, |x, y| [90 + x as u8, 100, 120 + y as u8]),
        big_cache(),
    );
    let (plain, marked) = tiles_with_and_without(&mid, &doc);
    assert_eq!(plain, marked);
    let off = mid
        .display_tile_with(&doc, id, &IccProfile::srgb(), Overlay::default())
        .unwrap();
    assert_eq!(off, plain);

    // All clipped: every pixel is marked, the border too.
    let white = Renderer::new(srgb_holding(64, 48, |_, _| [255, 255, 255]), big_cache());
    let (plain, marked) = tiles_with_and_without(&white, &doc);
    assert_ne!(plain, marked);
    assert_eq!((marked.width, marked.height), (64, 48));
    assert!(marked.rgba.as_chunks::<4>().0.iter().all(|p| *p == RED));
    let black = Renderer::new(srgb_holding(64, 48, |_, _| [0, 0, 0]), big_cache());
    let (_, marked) = tiles_with_and_without(&black, &doc);
    assert!(marked.rgba.as_chunks::<4>().0.iter().all(|p| *p == BLUE));

    // Mixed: white, a mid colour, black and a grey in bands.
    let mixed = Renderer::new(
        srgb_holding(64, 48, |x, _| match x {
            0..=19 => [255, 255, 255],
            20..=39 => [120, 130, 140],
            40..=49 => [0, 0, 0],
            _ => [128, 128, 128],
        }),
        big_cache(),
    );
    let (plain, marked) = tiles_with_and_without(&mixed, &doc);
    for y in [0i64, 20, 47] {
        for x in 0..64i64 {
            let want = match x {
                0..=19 => RED,
                40..=49 => BLUE,
                _ => px(&plain, x, y),
            };
            assert_eq!(px(&marked, x, y), want, "at {x},{y}");
        }
    }
    // Where unmarked, every byte is the plain tile's, dither and all.
    assert_eq!(px(&marked, 30, 10), px(&plain, 30, 10));

    // It follows the tone: with Levels' input white at 0.3, every pixel
    // at or above it clips, though none is white in the scan.
    let toned = with_tone(
        {
            let mut tone = Tone::default();
            tone.levels.master.in_white = 0.3;
            tone
        },
        0,
    );
    let (plain, marked) = tiles_with_and_without(&mid, &toned);
    assert_ne!(plain, marked);
    assert_eq!(px(&marked, 10, 10), RED);
    // One channel at the end is enough: red alone is pushed to its top.
    let one_channel = with_tone(
        {
            let mut tone = Tone::default();
            tone.levels.red.in_white = 0.2;
            tone
        },
        0,
    );
    let (_, marked) = tiles_with_and_without(&mid, &one_channel);
    assert_eq!(px(&marked, 10, 10), RED);
    // A pixel clipped at both ends is a highlight: red wins over blue.
    let both = with_tone(
        {
            let mut tone = Tone::default();
            tone.levels.red.in_white = 0.2;
            tone.levels.green.out_white = 0.0;
            tone
        },
        0,
    );
    let (_, marked) = tiles_with_and_without(&mid, &both);
    assert_eq!(px(&marked, 10, 10), RED);
    // With only the shadow side, it is blue.
    let shadows = with_tone(
        {
            let mut tone = Tone::default();
            tone.levels.green.out_white = 0.0;
            tone
        },
        0,
    );
    let (_, marked) = tiles_with_and_without(&mid, &shadows);
    assert_eq!(px(&marked, 10, 10), BLUE);
}

#[test]
fn the_overlay_is_the_same_on_every_tile_and_in_the_border() {
    // Over more than one tile: a pixel's mark doesn't depend on which tile
    // draws it, and a tile's border holds its neighbour's marks.
    let (w, h) = (700u32, 300u32);
    let scan = srgb_holding(w, h, |x, y| match (x / 37 + y / 41) % 3 {
        0 => [255, 255, 255],
        1 => [0, 0, 0],
        _ => [128, 100, 90],
    });
    let r = Renderer::new(scan, big_cache());
    let doc = EditDoc::default();
    let overlay = Overlay { clipping: true };
    let tile = |tx| {
        r.display_tile_with(
            &doc,
            TileId {
                level: 0,
                tx,
                ty: 0,
            },
            &IccProfile::srgb(),
            overlay,
        )
        .unwrap()
    };
    let (left, right) = (tile(0), tile(1));
    for y in 0..300i64 {
        assert_eq!(
            px(&left, 512, y),
            px(&right, 0, y),
            "row {y}: left's border"
        );
        assert_eq!(
            px(&right, -1, y),
            px(&left, 511, y),
            "row {y}: right's border"
        );
    }
}

#[test]
fn the_overlay_never_leaks_into_other_tiles_or_exports() {
    let scan = srgb_holding(600, 400, |x, y| {
        if (x / 50 + y / 50) % 2 == 0 {
            [255, 255, 255]
        } else {
            [120, 130, 140]
        }
    });
    let cache = big_cache();
    let r = Renderer::new(scan.clone(), Arc::clone(&cache));
    let doc = with_tone(colour_tone(), 0);
    let id = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };
    let display = IccProfile::srgb();

    // What a fresh renderer on its own cache draws, plain.
    let fresh = Renderer::new(scan.clone(), big_cache());
    let reference = fresh.display_tile(&doc, id, &display).unwrap();
    // How many working tiles drawing that tile takes: the same number, once,
    // with the overlay.
    let tiles_needed = fresh.stats().working_tiles_made;
    let mut rows = vec![0.0f32; 400 * 600 * 3];
    fresh.working_rows(&doc, 0, 400, &mut rows).unwrap();
    let preview = render_preview(
        &scan.level0,
        LevelAt::of_level0(&scan.level0),
        &IccProfile::srgb(),
        &doc,
        &Develop::build(&doc, scan.level0.channels),
        256,
    )
    .unwrap();

    // Draw it with the overlay on the shared cache, twice, then plain.
    let marked = r
        .display_tile_with(&doc, id, &display, Overlay { clipping: true })
        .unwrap();
    assert_ne!(marked, reference, "the overlay changed something here");
    let again = r
        .display_tile_with(&doc, id, &display, Overlay { clipping: true })
        .unwrap();
    assert_eq!(again, marked);
    let after = r.display_tile(&doc, id, &display).unwrap();
    assert_eq!(after, reference, "a plain tile after an overlaid one");
    assert_eq!(
        r.stats().working_tiles_made,
        tiles_needed,
        "the overlay used the working tiles a plain tile does, made once"
    );

    // Exports and previews don't take an overlay: what they give is the
    // same after overlaid tiles were drawn.
    let mut rows_after = vec![0.0f32; 400 * 600 * 3];
    r.working_rows(&doc, 0, 400, &mut rows_after).unwrap();
    assert_eq!(rows_after, rows);
    let preview_after = render_preview(
        &scan.level0,
        LevelAt::of_level0(&scan.level0),
        &IccProfile::srgb(),
        &doc,
        &Develop::build(&doc, scan.level0.channels),
        256,
    )
    .unwrap();
    assert_eq!(preview_after, preview);
}
