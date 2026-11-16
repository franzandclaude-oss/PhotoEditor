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
    CacheKey, DisplayTile, EditDoc, EngineError, GUTTER, Geometry, Linearizer, Raster, Renderer,
    Scan, ScanMemory, TILE, TileCache, TileId, Tone, build_reduced, cache_budget,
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
        geometry: Geometry { quarter_turns },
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
    let (w, h, rgb) = render_preview(&level, &IccProfile::srgb(), &turned(1), 256).unwrap();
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
    let (w, h, rgb) = render_preview(&level, &IccProfile::srgb(), &turned(0), 256).unwrap();
    assert_eq!((w, h), (256, 192));
    assert_eq!(rgb[..3], [0, 0, 0]);
    assert_eq!(rgb[255 * 3..256 * 3], [255, 255, 255]);

    // Never enlarged, and then the pixels are the source's own.
    let small = level_of(40, 30, 3, |x, y| (x * 5 + y) as u8);
    let (w, h, rgb) = render_preview(&small, &IccProfile::srgb(), &turned(0), 256).unwrap();
    assert_eq!((w, h), (40, 30));
    for y in 0..30u32 {
        for x in 0..40u32 {
            let got = rgb[((y * 40 + x) * 3) as usize];
            assert!(got.abs_diff((x * 5 + y) as u8) <= 1, "({x}, {y})");
        }
    }

    // A grey level gives neutral RGB.
    let grey = level_of(400, 300, 1, |x, y| ((x + y) % 256) as u8);
    let (w, h, rgb) = render_preview(&grey, &IccProfile::gray_gamma22(), &turned(1), 256).unwrap();
    assert_eq!((w, h), (192, 256));
    assert_eq!(rgb.len(), 192 * 256 * 3);
    let mut distinct = std::collections::HashSet::new();
    for &[red, green, blue] in rgb.as_chunks::<3>().0 {
        assert!(red == green && green == blue, "{red} {green} {blue}");
        distinct.insert(red);
    }
    assert!(distinct.len() > 50, "the preview is not flat");

    // A profile of the wrong kind is refused.
    assert!(render_preview(&grey, &IccProfile::srgb(), &turned(0), 256).is_err());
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
    let (w, h, toned) = render_preview(&scan.level0, &input, &doc, 512).unwrap();
    let (_, _, plain) = render_preview(&scan.level0, &input, &turned(1), 512).unwrap();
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
    let (_, _, rgb) = render_preview(&grey.level0, &input, &doc, 256).unwrap();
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
    let (w, h, rgb) = render_preview(&level, &srgb, &doc, 200).unwrap();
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
