//! The film-border trim in the geometry (stage 3, Task 6, engine half):
//! `Geometry::placed` and everything that draws through it.

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, load, progress, write_file};
use pe_color::IccProfile;
use pe_engine::{
    Destination, Develop, EditDoc, ExportFormat, ExportSize, ExportSpec, Geometry, LevelAt,
    Linearizer, OutputProfile, Raster, Renderer, Scan, ScanMemory, TileCache, Trim, build_reduced,
    export, level_dims, reduced_bytes_needed, render_preview,
};
use pe_io::{SampleDepth, Samples, TiffSource};
use pe_testkit::{Chan, Depth, Endian, PageSpec, Strips, write_tiff};
use std::collections::HashSet;
use std::fs;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

// ---------------------------------------------------------------- helpers

/// A small seeded generator (xorshift), so the "random" cases are the same
/// every run.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A number in `0..n` (`n > 0`).
    fn below(&mut self, n: u32) -> u32 {
        (self.next() % u64::from(n)) as u32
    }
}

fn geometry(turns: u8, trim: Option<Trim>) -> Geometry {
    Geometry {
        quarter_turns: turns,
        trim,
    }
}

/// The size of level `n` of a scan `w` × `h`.
fn level_size(w: u32, h: u32, n: u8) -> (u32, u32) {
    let s = 1u32 << n;
    (w.div_ceil(s), h.div_ceil(s))
}

/// A pattern scan loaded from a generated file (8 or 16 bit RGB).
fn pattern_scan(width: u32, height: u32, depth: Depth) -> Scan {
    let dir = tempfile::tempdir().unwrap();
    let spec = PageSpec {
        strips: Strips::Rows(64),
        icc: Some(IccProfile::srgb().bytes().to_vec()),
        ..PageSpec::new(width, height, depth, Chan::Rgb)
    };
    let path = write_file(dir.path(), "scan.tif", &write_tiff(&[spec], Endian::Little));
    let mem = ScanMemory::new(512 * MIB);
    load(&path, &mem, &Linearizer::identity()).unwrap()
}

/// An 8-bit RGB scan whose pixels are `pixel(x, y)`, with its reduced
/// levels.
fn custom_scan(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 3]) -> Scan {
    let base = pattern_scan(width, height, Depth::U8);
    let mem = ScanMemory::new(64 * MIB);
    let mut grant = mem
        .reserve(u64::from(width) * u64::from(height) * 3)
        .unwrap();
    let mut raster = Raster::alloc(width, height, 3, SampleDepth::U8, &mut grant).unwrap();
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&pixel(x, y));
        }
    }
    raster.samples = Samples::U8(pixels);
    let grant = mem
        .reserve(reduced_bytes_needed(width, height, 3, SampleDepth::U8).unwrap())
        .unwrap();
    let cancel = AtomicBool::new(false);
    let reduced = build_reduced(
        &raster,
        &Linearizer::identity(),
        base.reduced.built_for,
        grant,
        &progress(&cancel),
    )
    .unwrap();
    Scan {
        level0: Arc::new(raster),
        ..base
    }
    .with_reduced(reduced)
}

fn doc_with(turns: u8, trim: Option<Trim>) -> EditDoc {
    EditDoc {
        geometry: geometry(turns, trim),
        ..EditDoc::default()
    }
}

fn renderer(scan: &Scan) -> Renderer {
    Renderer::new(scan.clone(), Arc::new(TileCache::new(128 * MIB)))
}

fn read_tiff16(path: &Path) -> (usize, usize, Vec<u16>) {
    let mut tiff = TiffSource::open(BufReader::new(fs::File::open(path).unwrap())).unwrap();
    let page = tiff.image_page().clone();
    let Samples::U16(samples) = tiff.read_rows(page.index, 0, page.height).unwrap() else {
        panic!("not 16-bit")
    };
    (page.width as usize, page.height as usize, samples)
}

fn export_tiff16(scan: &Scan, doc: &EditDoc, dest: &Path) -> Result<(), pe_engine::EngineError> {
    let level0 = scan.level0_only();
    let r = Renderer::new(level0.clone(), Arc::new(TileCache::new(32 * MIB)));
    let spec = ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: true,
        },
        size: ExportSize::Original,
        profile: OutputProfile::Srgb,
    };
    let cancel = AtomicBool::new(false);
    export(
        &r,
        &level0,
        doc,
        &spec,
        None,
        dest,
        Destination::Absent,
        &ScanMemory::new(256 * MIB),
        &progress(&cancel),
    )
}

// ------------------------------------------------------------ the mapping

/// With no trim, `placed` is the old functions, at every level, for every
/// turn. All 81 sizes from 1 × 1 to 9 × 9 are checked pixel by pixel; four
/// large ones (the longest strip, a tile-sized scan, a square) at the
/// corners, along the edges and at 1,000 seeded pixels.
#[test]
fn no_trim_changes_nothing() {
    let mut sizes: Vec<(u32, u32)> = (1..=9).flat_map(|w| (1..=9).map(move |h| (w, h))).collect();
    sizes.extend([(23_651, 64), (64, 23_651), (1200, 800), (4096, 4096)]);
    let mut rng = Seeded(0x9e37_79b9_7f4a_7c15);
    for (w0, h0) in sizes {
        let small = w0 <= 9 && h0 <= 9;
        for turns in 0..4u8 {
            let old = geometry(turns, None);
            for n in 0..6u8 {
                let (w, h) = level_size(w0, h0, n);
                let placed = old.placed((w0, h0), n, (w, h));
                let label = format!("{w0}x{h0} turns {turns} level {n}");
                assert_eq!(placed.output_size(), old.output_size(w, h), "{label}");
                assert_eq!(placed.origin_offset(), (0, 0), "{label}");
                let (ow, oh) = placed.output_size();
                let mut points: Vec<(u32, u32)> = Vec::new();
                if small || u64::from(ow) * u64::from(oh) <= 5_000 {
                    points.extend((0..oh).flat_map(|y| (0..ow).map(move |x| (x, y))));
                } else {
                    points.extend([(0, 0), (ow - 1, 0), (0, oh - 1), (ow - 1, oh - 1)]);
                    points.extend((0..ow).flat_map(|x| [(x, 0), (x, oh - 1)]));
                    points.extend((0..oh).flat_map(|y| [(0, y), (ow - 1, y)]));
                    for _ in 0..1000 {
                        points.push((rng.below(ow), rng.below(oh)));
                    }
                }
                for (x, y) in points {
                    let source = old.source_of(x, y, w, h);
                    assert_eq!(placed.source_of(x, y), source, "{label} at ({x}, {y})");
                    assert_eq!(
                        placed.output_of(source.0, source.1),
                        Some(old.output_of(source.0, source.1, w, h)),
                        "{label} at ({x}, {y})"
                    );
                }
            }
        }
    }
}

/// Worked rounding at a reduced level: inward, a single pixel kept where
/// inward leaves none, and what the offset is in each case.
#[test]
fn a_trim_is_rounded_inward_at_a_reduced_level() {
    let trim = Trim {
        x0: 100,
        y0: 100,
        x1: 164,
        y1: 164,
    };
    let g = geometry(0, Some(trim));
    let at = |n: u8| g.placed((1000, 800), n, level_size(1000, 800, n));
    let kept = |n: u8| at(n).kept();
    assert_eq!(kept(0), (100, 100, 164, 164));
    assert_eq!(kept(1), (50, 50, 82, 82));
    assert_eq!(kept(2), (25, 25, 41, 41));
    // 100 / 8 = 12.5 up to 13; 164 / 8 = 20.5 down to 20.
    assert_eq!(kept(3), (13, 13, 20, 20));
    assert_eq!(at(3).origin_offset(), (4, 4));
    assert_eq!(at(3).output_size(), (7, 7));
    // Level 5: ceil(100 / 32) = 4, floor(164 / 32) = 5: one pixel.
    assert_eq!(kept(5), (4, 4, 5, 5));
    // Level 6: inward leaves nothing (2 up, 2 down). The pixel holding the
    // trim's middle (132 / 64 = 2) is kept, which starts at 128, past the
    // trim's corner: offset 28.
    assert_eq!(kept(6), (2, 2, 3, 3));
    assert_eq!(at(6).origin_offset(), (28, 28));
    // A pixel that starts before the trim's corner gives a negative offset:
    // 130 .. 194 at level 7 (128 each): the middle, 162, is in pixel 1,
    // which starts at 128, 2 before the corner.
    let g = geometry(
        0,
        Some(Trim {
            x0: 130,
            y0: 130,
            x1: 194,
            y1: 194,
        }),
    );
    let placed = g.placed((1000, 800), 7, level_size(1000, 800, 7));
    assert_eq!(placed.kept(), (1, 1, 2, 2));
    assert_eq!(placed.origin_offset(), (-2, -2));
}

/// The trim and then the turn: every output pixel comes from one pixel of
/// the level's trim, no two share one, `output_of` undoes `source_of`, and
/// a pixel outside the trim has no place in the picture.
#[test]
fn trim_and_turn_map_every_pixel_once() {
    let mut rng = Seeded(42);
    let (w0, h0) = (301u32, 203u32);
    for _ in 0..40 {
        let x0 = rng.below(w0 - 1);
        let y0 = rng.below(h0 - 1);
        let trim = Trim {
            x0,
            y0,
            x1: x0 + 1 + rng.below(w0 - x0),
            y1: y0 + 1 + rng.below(h0 - y0),
        };
        for turns in 0..4u8 {
            let g = geometry(turns, Some(trim));
            for n in 0..5u8 {
                let size = level_size(w0, h0, n);
                let placed = g.placed((w0, h0), n, size);
                let (kx0, ky0, kx1, ky1) = placed.kept();
                assert!(kx0 < kx1 && ky0 < ky1 && kx1 <= size.0 && ky1 <= size.1);
                let (ow, oh) = placed.output_size();
                let (kw, kh) = (kx1 - kx0, ky1 - ky0);
                assert_eq!((ow, oh), if turns % 2 == 1 { (kh, kw) } else { (kw, kh) });
                let label = format!("{trim:?} turns {turns} level {n}");
                let mut seen = HashSet::new();
                for y in 0..oh {
                    for x in 0..ow {
                        let (sx, sy) = placed.source_of(x, y);
                        assert!(
                            (kx0..kx1).contains(&sx) && (ky0..ky1).contains(&sy),
                            "{label}: ({x}, {y}) comes from ({sx}, {sy})"
                        );
                        assert!(seen.insert((sx, sy)), "{label}: {sx}, {sy} used twice");
                        assert_eq!(placed.output_of(sx, sy), Some((x, y)), "{label}");
                    }
                }
                assert_eq!(seen.len() as u64, u64::from(ow) * u64::from(oh));
                // Everything else in the level is outside the picture.
                for sy in 0..size.1 {
                    for sx in 0..size.0 {
                        if !seen.contains(&(sx, sy)) {
                            assert_eq!(placed.output_of(sx, sy), None, "{label}: {sx}, {sy}");
                        }
                    }
                }
            }
        }
    }
}

/// A6: at a reduced level, no pixel averages border with picture. Every
/// pixel kept, taken back to level 0, lies inside the trim, except along a
/// side that is kept at one pixel.
#[test]
fn a_reduced_level_shows_no_border() {
    let (w0, h0) = (700u32, 500u32);
    // Each side off the 2^n grid for every n up to 6.
    let trims = [
        Trim {
            x0: 13,
            y0: 7,
            x1: 603,
            y1: 411,
        },
        Trim {
            x0: 37,
            y0: 21,
            x1: 99,
            y1: 99,
        },
        Trim {
            x0: 129,
            y0: 65,
            x1: 193,
            y1: 129,
        },
        Trim {
            x0: 1,
            y0: 3,
            x1: 667,
            y1: 497,
        },
    ];
    for trim in trims {
        for turns in 0..4u8 {
            let g = geometry(turns, Some(trim));
            for n in 0..=6u8 {
                let s = 1u32 << n;
                let size = level_size(w0, h0, n);
                let placed = g.placed((w0, h0), n, size);
                let (kx0, ky0, kx1, ky1) = placed.kept();
                let (one_wide, one_high) = (kx1 - kx0 == 1, ky1 - ky0 == 1);
                for ky in ky0..ky1 {
                    for kx in kx0..kx1 {
                        let (left, right) = (kx * s, ((kx + 1) * s).min(w0));
                        let (top, bottom) = (ky * s, ((ky + 1) * s).min(h0));
                        if !one_wide {
                            assert!(
                                left >= trim.x0 && right <= trim.x1,
                                "{trim:?} level {n}: pixel {kx} spans {left}..{right}"
                            );
                        }
                        if !one_high {
                            assert!(
                                top >= trim.y0 && bottom <= trim.y1,
                                "{trim:?} level {n}: row {ky} spans {top}..{bottom}"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// A trim past the scan (a rescan of another size): clamped, and nothing
/// left means no trim; never a panic.
#[test]
fn a_trim_past_the_scan_is_clamped_or_ignored() {
    let (w0, h0) = (200u32, 150u32);
    let partly = Trim {
        x0: 100,
        y0: 50,
        x1: 500,
        y1: 400,
    };
    let g = geometry(0, Some(partly));
    for n in 0..3u8 {
        let size = level_size(w0, h0, n);
        let placed = g.placed((w0, h0), n, size);
        let (_, _, kx1, ky1) = placed.kept();
        assert!(kx1 <= size.0 && ky1 <= size.1);
    }
    assert_eq!(g.placed((w0, h0), 0, (w0, h0)).kept(), (100, 50, 200, 150));
    for nothing in [
        Trim {
            x0: 300,
            y0: 300,
            x1: 500,
            y1: 400,
        },
        Trim {
            x0: 100,
            y0: 100,
            x1: 100,
            y1: 120,
        },
        Trim {
            x0: 150,
            y0: 10,
            x1: 20,
            y1: 90,
        },
        Trim {
            x0: u32::MAX - 1,
            y0: 0,
            x1: u32::MAX,
            y1: u32::MAX,
        },
    ] {
        for n in 0..3u8 {
            let size = level_size(w0, h0, n);
            let placed = geometry(1, Some(nothing)).placed((w0, h0), n, size);
            assert_eq!(placed.output_size(), (size.1, size.0), "{nothing:?}");
            assert_eq!(placed.origin_offset(), (0, 0));
        }
    }
    // A level of no pixels, and a scan of none, do not panic.
    let _ = g.placed((0, 0), 0, (0, 0)).output_size();
    let _ = g.placed((w0, h0), 9, (0, 0)).source_of(0, 0);
}

// --------------------------------------------------- what is drawn from it

/// A 16-bit TIFF export at the original size of a trimmed, turned scan is
/// the same rectangle cut from the untrimmed export, byte for byte; the
/// stored preview is of the trimmed picture, scaled.
#[test]
fn the_export_and_preview_are_the_trimmed_picture() {
    let (w0, h0) = (200u32, 150u32);
    let scan = pattern_scan(w0, h0, Depth::U16);
    let trim = Trim {
        x0: 37,
        y0: 21,
        x1: 171,
        y1: 133,
    };
    let dir = tempfile::tempdir().unwrap();
    for turns in 0..4u8 {
        let whole = doc_with(turns, None);
        let cut = doc_with(turns, Some(trim));
        let (whole_file, cut_file) = (
            dir.path().join(format!("whole{turns}.tif")),
            dir.path().join(format!("cut{turns}.tif")),
        );
        export_tiff16(&scan, &whole, &whole_file).unwrap();
        export_tiff16(&scan, &cut, &cut_file).unwrap();
        let (ww, wh, whole_px) = read_tiff16(&whole_file);
        let (cw, ch, cut_px) = read_tiff16(&cut_file);
        let placed = cut.geometry.placed((w0, h0), 0, (w0, h0));
        assert_eq!((cw as u32, ch as u32), placed.output_size());
        let expected_size = if turns % 2 == 1 {
            (trim.y1 - trim.y0, trim.x1 - trim.x0)
        } else {
            (trim.x1 - trim.x0, trim.y1 - trim.y0)
        };
        assert_eq!((cw as u32, ch as u32), expected_size);
        for y in 0..ch as u32 {
            for x in 0..cw as u32 {
                let (sx, sy) = placed.source_of(x, y);
                // Where that scan pixel lands in the untrimmed picture.
                let (wx, wy) = whole.geometry.output_of(sx, sy, w0, h0);
                assert!((wx as usize) < ww && (wy as usize) < wh);
                let from = (wy as usize * ww + wx as usize) * 3;
                let to = (y as usize * cw + x as usize) * 3;
                assert_eq!(
                    cut_px[to..to + 3],
                    whole_px[from..from + 3],
                    "turns {turns} at ({x}, {y})"
                );
            }
        }

        // The stored preview: the trimmed picture, never larger than 64.
        let develop = Develop::build(&cut, 3);
        let (pw, ph, rgb) = render_preview(
            &scan.level0,
            LevelAt::of_level0(&scan.level0),
            &IccProfile::srgb(),
            &cut,
            &develop,
            64,
        )
        .unwrap();
        let (tw, th) = expected_size;
        let longer = tw.max(th);
        let fit = |side: u32| (side * 64 + longer / 2) / longer;
        assert_eq!((pw, ph), (fit(tw), fit(th)), "turns {turns}");
        assert_eq!(rgb.len(), (pw * ph * 3) as usize);
    }
}

/// A scan with a pure red border and a grey inside: once trimmed (off the
/// 2^n grid), no red is counted, at level 0 and at the fit level.
#[test]
fn histogram_counts_only_inside_the_trim() {
    let (w0, h0) = (700u32, 500u32);
    let trim = Trim {
        x0: 37,
        y0: 21,
        x1: 611,
        y1: 459,
    };
    let scan = custom_scan(w0, h0, |x, y| {
        let inside = (trim.x0..trim.x1).contains(&x) && (trim.y0..trim.y1).contains(&y);
        if inside { [128, 128, 128] } else { [255, 0, 0] }
    });
    let r = renderer(&scan);
    // The control: untrimmed, the red is there.
    let untrimmed = r.histogram(&doc_with(0, None), 0).unwrap();
    assert_ne!(untrimmed.red, untrimmed.green);
    assert!(scan.level_count() >= 2);
    for turns in [0u8, 1] {
        let doc = doc_with(turns, Some(trim));
        for level in 0..scan.level_count() {
            let placed = doc.geometry.placed(
                (w0, h0),
                level,
                (scan.level(level).width, scan.level(level).height),
            );
            let (w, h) = placed.output_size();
            for hist in [
                r.histogram(&doc, level).unwrap(),
                r.histograms(&doc, level).unwrap().picture,
            ] {
                assert_eq!(hist.pixels, u64::from(w) * u64::from(h), "level {level}");
                assert_eq!(hist.red, hist.green, "level {level}");
                assert_eq!(hist.green, hist.blue, "level {level}");
            }
            let all = r.histograms(&doc, level).unwrap();
            assert_eq!(all.levels_input.pixels, u64::from(w) * u64::from(h));
            assert_eq!(all.curves_input.pixels, u64::from(w) * u64::from(h));
        }
    }
}

/// A tone eyedropper square at the corner of the trimmed picture reads
/// only kept pixels, at level 0 and at a reduced level.
#[test]
fn a_sample_is_inside_the_trim() {
    let (w0, h0) = (700u32, 500u32);
    let trim = Trim {
        x0: 37,
        y0: 21,
        x1: 611,
        y1: 459,
    };
    let scan = custom_scan(w0, h0, |x, y| {
        let inside = (trim.x0..trim.x1).contains(&x) && (trim.y0..trim.y1).contains(&y);
        if inside { [128, 128, 128] } else { [255, 0, 0] }
    });
    let r = renderer(&scan);
    for turns in 0..4u8 {
        let doc = doc_with(turns, Some(trim));
        for level in 0..scan.level_count() {
            let (ow, oh) = r.output_size(&doc, level);
            let placed = doc.geometry.placed(
                (w0, h0),
                level,
                (scan.level(level).width, scan.level(level).height),
            );
            assert_eq!(placed.output_size(), (ow, oh));
            for (x, y) in [(0, 0), (ow - 1, 0), (0, oh - 1), (ow - 1, oh - 1)] {
                // A square reaching out past every side, clamped to the
                // picture, and one far outside it.
                for (cx, cy) in [(x, y), (x + 500, y + 500)] {
                    let got = r.sample_both(&doc, level, cx, cy, 8).unwrap();
                    let [red, green, blue] = got.scanner;
                    // Grey through the profile is grey to within rounding;
                    // a red pixel in the square would move it by far more.
                    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
                    assert!(
                        near(red, green) && near(green, blue),
                        "turns {turns} level {level} at ({x}, {y}): {:?}",
                        got.scanner
                    );
                    let [r_in, g_in, b_in] = got.tone.levels_in;
                    assert!(
                        near(r_in, g_in) && near(g_in, b_in),
                        "{:?}",
                        got.tone.levels_in
                    );
                }
            }
        }
    }
}

/// A document whose trim lies partly or wholly outside the scan draws,
/// samples, counts, previews and exports without a panic.
#[test]
fn a_trim_past_the_scan_draws_without_panic() {
    let (w0, h0) = (200u32, 150u32);
    let scan = pattern_scan(w0, h0, Depth::U16);
    let r = renderer(&scan);
    let display = IccProfile::srgb();
    let dir = tempfile::tempdir().unwrap();
    let trims = [
        // Partly outside.
        Trim {
            x0: 100,
            y0: 50,
            x1: 500,
            y1: 400,
        },
        // Wholly outside.
        Trim {
            x0: 300,
            y0: 300,
            x1: 500,
            y1: 400,
        },
        // Upside down, and empty.
        Trim {
            x0: 150,
            y0: 90,
            x1: 20,
            y1: 10,
        },
        Trim {
            x0: 50,
            y0: 50,
            x1: 50,
            y1: 50,
        },
    ];
    for (i, trim) in trims.into_iter().enumerate() {
        for turns in [0u8, 1] {
            let doc = doc_with(turns, Some(trim));
            for level in 0..scan.level_count() {
                let (w, h) = r.output_size(&doc, level);
                assert!(w > 0 && h > 0, "{trim:?}");
                for id in r.tiles_in(&doc, level, 0, 0, w, h) {
                    r.display_tile(&doc, id, &display).unwrap();
                }
                r.histogram(&doc, level).unwrap();
                r.histograms(&doc, level).unwrap();
                r.sample_both(&doc, level, w - 1, h - 1, 4).unwrap();
                r.sample_both(&doc, level, u32::MAX, u32::MAX, 4).unwrap();
            }
            let develop = Develop::build(&doc, 3);
            let small = scan.smallest_level();
            let at = scan.smallest_level_at();
            render_preview(&small, at, &display, &doc, &develop, 64).unwrap();
            render_preview(
                &scan.level0,
                LevelAt::of_level0(&scan.level0),
                &display,
                &doc,
                &develop,
                64,
            )
            .unwrap();
            let dest = dir.path().join(format!("out{i}-{turns}.tif"));
            export_tiff16(&scan, &doc, &dest).unwrap();
            let (ew, eh, _) = read_tiff16(&dest);
            let (w, h) = r.output_size(&doc, 0);
            assert_eq!((ew as u32, eh as u32), (w, h));
        }
    }
    // The sizes of the levels used above are the pyramid's.
    assert_eq!(level_dims(w0, h0).len(), scan.level_count() as usize);
}
