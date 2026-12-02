//! Real-sample checks (plan, Tasks 6b and 17): every scan under `samples/`
//! opens and loads, is what the plan's table says it is (pages, scan type,
//! notice), draws a display tile, exports at 512 px and reads back, exports
//! again with a fixed tone (stage 2) and reads back, and is left byte for
//! byte as it was.
//!
//! The samples are the owner's photographs and are not in the repository.
//! Without them (as in CI) this test prints a note and passes. Set
//! `PE_SAMPLES` to use a folder other than `samples/` at the workspace root.

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, colour_tone, load, progress, toned_tone};
use pe_color::IccProfile;
use pe_engine::{
    AutoMode, Destination, DestinationNow, EditDoc, ExportFormat, ExportSize, ExportSpec,
    InputProfileChoice, Linearizer, Notice, OutputProfile, Renderer, ScanMemory, ScanType,
    SourceFile, TileCache, TileId, Tone, classify, destination_now, export, level_dims,
    output_pixels, peek_meta, resolve_input_profile, scan_bytes_needed,
};
use pe_io::{Channels, PageRole, SampleDepth, Samples, TiffSource};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

fn samples_dir() -> Option<PathBuf> {
    let dir = match std::env::var_os("PE_SAMPLES") {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    };
    dir.is_dir().then_some(dir)
}

fn tiffs_under(dir: &Path, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            tiffs_under(&path, found);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff"))
        {
            found.push(path);
        }
    }
}

fn whole_file_hash(path: &Path) -> String {
    let mut file = File::open(path).unwrap();
    let mut hasher = blake3::Hasher::new();
    let mut block = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut block).unwrap();
        if n == 0 {
            break;
        }
        hasher.update(&block[..n]);
    }
    hasher.finalize().to_hex().to_string()
}

/// How many thumbnail pages a sample may have.
enum Thumbnails {
    Exactly(usize),
    AtMost(usize),
}

/// One row of the expected table (plan, Task 17 step 1).
struct Expected {
    channels: Channels,
    depth: SampleDepth,
    size: Option<(u32, u32)>,
    thumbnails: Thumbnails,
    infrared: bool,
    scan_type: ScanType,
    notice: Option<Notice>,
}

/// What the table says about the sample in `folder` called `name`; `None`
/// for a file the table does not cover.
fn expected(folder: &str, name: &str) -> Option<Expected> {
    use Channels::{Gray, Rgb};
    use SampleDepth::{U8, U16};
    use ScanType::{DevelopedPositive, RawNegative};
    let row = |channels, depth, size, thumbnails, infrared, scan_type, notice| {
        Some(Expected {
            channels,
            depth,
            size,
            thumbnails,
            infrared,
            scan_type,
            notice,
        })
    };
    let none = Thumbnails::Exactly(0);
    let one = Thumbnails::Exactly(1);
    // A developed scan with its own profile gives no notice; a grey one
    // without a profile is assumed to be Gray Gamma 2.2.
    let gray = Some(Notice::AssumedGrayGamma22);
    let dev = DevelopedPositive;
    match (folder, name) {
        ("35mm-colour", "64_Bit_HDRi_RAW.tif") => {
            row(Rgb, U16, Some((4569, 3018)), one, true, RawNegative, None)
        }
        // Ste's black-and-white 16-bit HDR raw negatives (Task 15): one
        // channel, no infrared page; read as raw negatives from SilverFast's
        // `Negative=Yes`, `HDRScan=Yes`.
        ("Raw", "64_Bit_HDRi_RAW BlackandWhite.tif") => row(
            Gray,
            U16,
            Some((4721, 3061)),
            Thumbnails::Exactly(2),
            false,
            RawNegative,
            None,
        ),
        ("Raw", "64_Bit_HDRi_RAW BW Soup.tif") => row(
            Gray,
            U16,
            Some((4662, 3085)),
            Thumbnails::Exactly(2),
            false,
            RawNegative,
            None,
        ),
        ("35mm-colour", "Few.tif" | "Lots.tif") => row(Rgb, U8, None, none, false, dev, None),
        ("35mm-colour", "Edited.tif") => row(Rgb, U16, Some((3000, 2186)), none, false, dev, None),
        ("35mm-bw", "OK.tif" | "BAD_WITH_NEWTON.tif") => row(Gray, U8, None, one, false, dev, gray),
        ("35mm-bw", _) => row(Gray, U8, None, none, false, dev, gray),
        ("120-colour", "OK_WITH_NEWTON.tif") => {
            row(Rgb, U8, Some((5445, 6793)), none, false, dev, None)
        }
        ("120-colour", "BAD.tif" | "EDITED.tif") => row(Rgb, U8, None, none, false, dev, None),
        ("120-bw", _) => row(Gray, U8, None, none, false, dev, gray),
        // "Some two-page".
        ("souped-colour", _) => row(Rgb, U8, None, Thumbnails::AtMost(1), false, dev, None),
        // The table lists no second page for the wide strip, but the file
        // has one: a 3427×437 reduced image, marked as such by SilverFast.
        ("souped-bw", _) => row(Gray, U8, Some((23651, 3021)), one, false, dev, gray),
        _ => None,
    }
}

/// The fixed tone every sample is also exported with.
fn sample_tone() -> Tone {
    let mut tone = colour_tone();
    tone.toning = toned_tone().toning;
    tone
}

#[test]
fn every_sample_opens_and_is_left_untouched() {
    let Some(dir) = samples_dir() else {
        println!("skipped: there is no samples/ folder here and PE_SAMPLES names none");
        return;
    };
    let mut files = Vec::new();
    tiffs_under(&dir, &mut files);
    if files.is_empty() {
        println!("skipped: no TIFF files under {}", dir.display());
        return;
    }
    let before: Vec<String> = files.iter().map(|path| whole_file_hash(path)).collect();

    // The ledger of the 8 GB laptop.
    let mem = ScanMemory::new(2 << 30);
    let out_dir = tempfile::tempdir().unwrap();
    let mut uncovered = Vec::new();
    for path in &files {
        let name = path.file_name().unwrap().to_str().unwrap();
        let folder = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|f| f.to_str())
            .unwrap_or_default();
        let shown = format!("{folder}/{name}");

        // Header only.
        let (image, meta) = peek_meta(path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        let header = SourceFile::open(path).unwrap().header().unwrap();
        assert_eq!(header.image, image, "{shown}");
        assert_eq!(header.meta, meta, "{shown}");

        // Page roles.
        let tiff = TiffSource::open(BufReader::new(File::open(path).unwrap())).unwrap();
        let count = |role| tiff.pages().iter().filter(|p| p.role == role).count();
        assert_eq!(count(PageRole::Image), 1, "{shown}");
        let (thumbnails, infrared) = (count(PageRole::Thumbnail), count(PageRole::Infrared));
        assert_eq!(infrared == 1, header.ir.is_some(), "{shown}");
        drop(tiff);

        // The film setup a first opening starts with, and the profile and
        // notice that follow from it.
        let doc = EditDoc {
            film: classify(&meta, image.channels, None),
            input_profile: InputProfileChoice::Auto,
            ..EditDoc::default()
        };
        let (_, notice) = resolve_input_profile(&meta, image.channels, &doc)
            .unwrap_or_else(|e| panic!("{shown}: {e}"));

        match expected(folder, name) {
            Some(want) => {
                assert_eq!(doc.film.scan_type, want.scan_type, "{shown}: scan type");
                assert_eq!(notice, want.notice, "{shown}: notice");
                assert_eq!(image.channels, want.channels, "{shown}");
                assert_eq!(image.depth, want.depth, "{shown}");
                if let Some(size) = want.size {
                    assert_eq!((image.width, image.height), size, "{shown}");
                }
                match want.thumbnails {
                    Thumbnails::Exactly(n) => assert_eq!(thumbnails, n, "{shown}: thumbnails"),
                    Thumbnails::AtMost(n) => assert!(thumbnails <= n, "{shown}: thumbnails"),
                }
                assert_eq!(infrared, usize::from(want.infrared), "{shown}: infrared");
            }
            None => uncovered.push(shown.clone()),
        }

        // The pixels.
        let needed = scan_bytes_needed(&header).unwrap();
        let scan =
            load(path, &mem, &Linearizer::identity()).unwrap_or_else(|e| panic!("{shown}: {e}"));
        assert_eq!(mem.used(), needed, "{shown}");
        assert_eq!(
            (scan.level0.width, scan.level0.height),
            (image.width, image.height),
            "{shown}"
        );
        assert_eq!(scan.level0.depth(), image.depth, "{shown}");
        let dims = level_dims(image.width, image.height);
        assert_eq!(usize::from(scan.level_count()), dims.len(), "{shown}");
        let smallest = scan.smallest_level();
        assert!(smallest.width.max(smallest.height) <= 512, "{shown}");
        assert_eq!(scan.ir.is_some(), header.ir.is_some(), "{shown}");
        if let (Some(ir), Some(page)) = (&scan.ir, &header.ir) {
            assert_eq!(
                (ir.width, ir.height, ir.channels),
                (page.width, page.height, 1)
            );
        }
        assert_eq!(scan.fingerprint.file_len, fs::metadata(path).unwrap().len());

        // A display tile from level 2 (or the smallest, if there are fewer).
        let level = 2.min(scan.level_count() - 1);
        let cache = Arc::new(TileCache::new(64 * MIB));
        let renderer = Renderer::new(scan.clone(), cache.clone());
        let tile = renderer
            .display_tile(
                &doc,
                TileId {
                    level,
                    tx: 0,
                    ty: 0,
                },
                &IccProfile::srgb(),
            )
            .unwrap_or_else(|e| panic!("{shown}: tile: {e}"));
        assert!(tile.width > 0 && tile.height > 0, "{shown}");
        let border = 2 * pe_engine::GUTTER;
        assert_eq!(
            tile.rgba.len(),
            ((tile.width + border) * (tile.height + border) * 4) as usize,
            "{shown}"
        );
        let (pixels4, _) = tile.rgba.as_chunks::<4>();
        assert!(
            pixels4.iter().any(|px| *px != pixels4[0]),
            "{shown}: the tile is one flat colour"
        );
        drop(renderer);

        // An export of level 0 alone, 512 px on the long edge, 16-bit TIFF.
        let level0 = scan.level0_only();
        let exporter = Renderer::new(level0.clone(), cache);
        let spec = ExportSpec {
            format: ExportFormat::Tiff {
                sixteen_bit: true,
                lzw: true,
            },
            size: ExportSize::LongEdgePx(512),
            profile: OutputProfile::Source,
        };
        let dest = out_dir.path().join("export.tif");
        let cancel = AtomicBool::new(false);
        export(
            &exporter,
            &level0,
            &doc,
            &spec,
            None,
            &dest,
            // The previous sample's export is replaced.
            match destination_now(&dest, &level0) {
                DestinationNow::Present(stamp) => Destination::Confirmed(stamp),
                _ => Destination::Absent,
            },
            &mem,
            &progress(&cancel),
        )
        .unwrap_or_else(|e| panic!("{shown}: export: {e}"));
        drop((exporter, level0));
        let (out_w, out_h) = output_pixels(&spec.size, image.width, image.height).unwrap();
        let mut out = TiffSource::open(BufReader::new(File::open(&dest).unwrap())).unwrap();
        let page = out.image_page().clone();
        assert_eq!((page.width, page.height), (out_w, out_h), "{shown}: export");
        assert_eq!(page.depth, SampleDepth::U16, "{shown}: export");
        assert_eq!(page.channels, image.channels, "{shown}: export");
        let Samples::U16(pixels) = out.read_rows(page.index, 0, page.height).unwrap() else {
            panic!("{shown}: the export is not 16-bit")
        };
        let spp = if image.channels == Channels::Gray {
            1
        } else {
            3
        };
        assert_eq!(pixels.len(), (out_w * out_h) as usize * spp, "{shown}");
        drop(out);
        fs::remove_file(&dest).unwrap();

        // The same with a fixed tone: balance, Levels, Curves, saturation
        // and toning (the toning counts on a grey scan, which so becomes
        // RGB; a colour scan stays colour).
        let toned = EditDoc {
            tone: sample_tone(),
            ..doc.clone()
        };
        let channels_after = toned.tone.output_channels(scan.level0.channels);
        let level0 = scan.level0_only();
        let exporter = Renderer::new(level0.clone(), Arc::new(TileCache::new(64 * MIB)));
        export(
            &exporter,
            &level0,
            &toned,
            &spec,
            None,
            &dest,
            Destination::Absent,
            &mem,
            &progress(&cancel),
        )
        .unwrap_or_else(|e| panic!("{shown}: toned export: {e}"));
        drop((exporter, level0));
        let mut out = TiffSource::open(BufReader::new(File::open(&dest).unwrap())).unwrap();
        let page = out.image_page().clone();
        assert_eq!((page.width, page.height), (out_w, out_h), "{shown}: toned");
        assert_eq!(page.channels, Channels::Rgb, "{shown}: toned");
        assert_eq!(channels_after, 3, "{shown}");
        let Samples::U16(toned_pixels) = out.read_rows(page.index, 0, page.height).unwrap() else {
            panic!("{shown}: the toned export is not 16-bit")
        };
        assert_eq!(toned_pixels.len(), (out_w * out_h) as usize * 3, "{shown}");
        if image.channels == Channels::Rgb {
            assert!(toned_pixels != pixels, "{shown}: the tone changed nothing");
        }
        drop(out);
        fs::remove_file(&dest).unwrap();

        println!(
            "ok  {shown}: {}×{} {:?} {:?}, {} page(s), {} levels, {:?}, notice {:?}, \
             tile at level {level}, export {out_w}×{out_h}",
            image.width,
            image.height,
            image.channels,
            image.depth,
            1 + thumbnails + infrared,
            dims.len(),
            doc.film.scan_type,
            notice,
        );
        drop(scan);
        // The smallest level is still held here, and so still counted.
        assert!(mem.used() > 0 || dims.len() == 1, "{shown}");
        drop(smallest);
        assert_eq!(mem.used(), 0, "{shown}");
    }

    // Nothing here writes to a scan. Prove it.
    for (path, hash) in files.iter().zip(&before) {
        assert_eq!(
            &whole_file_hash(path),
            hash,
            "{} was changed",
            path.display()
        );
    }
    println!(
        "{} samples opened; all are byte for byte as they were",
        files.len()
    );
    for shown in uncovered {
        println!("note: {shown} is not in the expected table; it was only loaded");
    }
}

/// Auto (stage 3, Task 7) on the raw negative sample: a valid result. The
/// sample's border is thin and uneven, so nothing is expected of the base:
/// how it was got and what was measured are written out for Billy to look
/// at. Its border shows on one side only (the top, 9 lines at the level
/// read), with no bare light, clipped light, holes or opaque holder to show
/// it is film, so since decision 205 its base is estimated (accepted).
#[test]
fn auto_on_the_raw_negative_sample() {
    let Some(dir) = samples_dir() else {
        println!("skipped: there is no samples/ folder here and PE_SAMPLES names none");
        return;
    };
    let path = dir.join("35mm-colour").join("64_Bit_HDRi_RAW.tif");
    if !path.is_file() {
        println!("skipped: {} is not here", path.display());
        return;
    }
    let before = whole_file_hash(&path);
    let mem = ScanMemory::new(2 << 30);
    let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
    let (width, height) = (scan.level0.width, scan.level0.height);
    let doc = EditDoc {
        film: classify(&scan.meta, Channels::Rgb, None),
        ..EditDoc::default()
    };
    assert_eq!(doc.film.scan_type, ScanType::RawNegative);
    let renderer = Renderer::new(scan, Arc::new(TileCache::new(64 * MIB)));
    let start = std::time::Instant::now();
    let result = renderer
        .auto_conversion(&doc, AutoMode::Start, None, true, None)
        .unwrap();
    let took = start.elapsed();
    result.conversion.validate().unwrap();
    let m = result.measured;
    assert!(m.x0 < m.x1 && m.x1 <= width && m.y0 < m.y1 && m.y1 <= height);
    println!(
        "64_Bit_HDRi_RAW.tif ({width} × {height}): Auto in {:.0} ms; base {:?} from {:?}; \
         measured x {}..{}, y {}..{} ({:.0} % of the scan); black {:?}, white {:?}; \
         median transmission {:?}",
        took.as_secs_f64() * 1000.0,
        result.conversion.base,
        result.conversion.base_from,
        m.x0,
        m.x1,
        m.y0,
        m.y1,
        f64::from(m.x1 - m.x0) * f64::from(m.y1 - m.y0) / (f64::from(width) * f64::from(height))
            * 100.0,
        result.conversion.shadows,
        result.conversion.highlights,
        result.median_transmission,
    );
    // No border to read (decision 205): the base is an estimate, which is
    // what the app's "base estimated" badge says (Task 8).
    assert_eq!(result.conversion.base_from, pe_engine::BaseFrom::Estimated);
    assert_eq!(whole_file_hash(&path), before, "the sample was changed");
}

/// Auto on Ste's 120 raw negative with bare light in it (an empty holder
/// window on the left, near full scale but mostly unclipped; an opaque
/// holder with a flared edge along the top; border below it and along the
/// bottom; the picture running off the right), scanned in negative mode and
/// again in positive mode (the same values; only the label differs).
/// Measured by hand: base about [0.305, 0.150, 0.056]; the bare light ends
/// near x 1,065, the film from about x 1,095, and below row 60 (level 0);
/// the left border ends near x 1,740 and the top one near row 320, where
/// thin foliage starts.
#[test]
fn auto_on_the_raw_negatives_with_bare_light() {
    let Some(dir) = samples_dir() else {
        println!("skipped: there is no samples/ folder here and PE_SAMPLES names none");
        return;
    };
    for (name, negative_mode) in [
        ("64BitRAW_Task7_negative.tif", true),
        ("64BitRAW_Task7.tif", false),
    ] {
        let path = dir.join("Raw").join(name);
        if !path.is_file() {
            println!("skipped: {} is not here", path.display());
            continue;
        }
        let before = whole_file_hash(&path);
        let mem = ScanMemory::new(4 << 30);
        let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
        let (width, height) = (scan.level0.width, scan.level0.height);
        let classified = classify(&scan.meta, Channels::Rgb, None);
        if negative_mode {
            assert_eq!(classified.scan_type, ScanType::RawNegative, "{name}");
        }
        // Auto reads the scanner's values whatever the scan type says.
        let doc = EditDoc {
            film: pe_engine::FilmSetup {
                scan_type: ScanType::RawNegative,
                ..classified
            },
            ..EditDoc::default()
        };
        let renderer = Renderer::new(scan, Arc::new(TileCache::new(64 * MIB)));
        let start = std::time::Instant::now();
        let result = renderer
            .auto_conversion(&doc, AutoMode::Start, None, true, None)
            .unwrap();
        let took = start.elapsed();
        let m = result.measured;
        println!(
            "{name} ({width} × {height}): Auto in {:.0} ms; base {:?} from {:?}; \
             measured x {}..{}, y {}..{}; black {:?}, white {:?}; median transmission {:?}",
            took.as_secs_f64() * 1000.0,
            result.conversion.base,
            result.conversion.base_from,
            m.x0,
            m.x1,
            m.y0,
            m.y1,
            result.conversion.shadows,
            result.conversion.highlights,
            result.median_transmission,
        );
        result.conversion.validate().unwrap();
        assert_eq!(
            result.conversion.base_from,
            pe_engine::BaseFrom::Border,
            "{name}"
        );
        // Measured by hand near the bare light: every channel within 2 %.
        let want = [0.305f32, 0.150, 0.056];
        for c in 0..3 {
            let got = result.conversion.base[c];
            assert!(
                (got - want[c]).abs() <= 0.02 * want[c],
                "{name}: base {:?}, by hand {want:?}",
                result.conversion.base
            );
        }
        // Never bare light (about 0.99 of full scale here).
        assert!(result.conversion.base.iter().all(|&b| b < 0.5), "{name}");
        // Past the bare light and the holder; and the border not run on far
        // into the picture (it ends near x 1,740, y 320).
        assert!(m.x0 >= 1_095 && m.y0 >= 60, "{name}: measured {m:?}");
        assert!(m.x0 <= 2_300 && m.y0 <= 400, "{name}: measured {m:?}");
        assert_eq!(whole_file_hash(&path), before, "{name} was changed");
    }
}

/// Ste's two black-and-white 16-bit raw negatives (Task 15): Auto converts
/// each (a one-channel conversion that validates), the converted photo is
/// one channel to the end, and a 512 px export written in Gray Gamma 2.2
/// is a grey file. The scans are left byte for byte as they were.
#[test]
fn auto_and_export_on_the_bw_raw_negatives() {
    let Some(dir) = samples_dir() else {
        println!("skipped: there is no samples/ folder here and PE_SAMPLES names none");
        return;
    };
    for name in [
        "64_Bit_HDRi_RAW BlackandWhite.tif",
        "64_Bit_HDRi_RAW BW Soup.tif",
    ] {
        let path = dir.join("Raw").join(name);
        if !path.is_file() {
            println!("skipped: {} is not here", path.display());
            continue;
        }
        let before = whole_file_hash(&path);
        let mem = ScanMemory::new(2 << 30);
        let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
        assert_eq!(scan.level0.channels, 1, "{name}");
        let film = classify(&scan.meta, Channels::Gray, None);
        assert_eq!(film.scan_type, ScanType::RawNegative, "{name}");
        let bare = EditDoc {
            film,
            ..EditDoc::default()
        };
        let renderer = Renderer::new(scan.clone(), Arc::new(TileCache::new(64 * MIB)));
        let start = std::time::Instant::now();
        let auto = renderer
            .auto_conversion(&bare, AutoMode::Start, None, true, None)
            .unwrap();
        println!(
            "{name}: Auto in {:.0} ms; base {:?} from {:?}; black {:?}, white {:?}",
            start.elapsed().as_secs_f64() * 1000.0,
            auto.conversion.base,
            auto.conversion.base_from,
            auto.conversion.shadows,
            auto.conversion.highlights,
        );
        auto.conversion.validate().unwrap();
        let doc = EditDoc {
            conversion: Some(auto.conversion),
            ..bare
        };
        assert_eq!(renderer.develop(&doc).out_channels(), 1, "{name}");

        let out_dir = tempfile::tempdir().unwrap();
        let dest = out_dir.path().join("out.tif");
        let spec = ExportSpec {
            format: ExportFormat::Tiff {
                sixteen_bit: true,
                lzw: false,
            },
            size: ExportSize::LongEdgePx(512),
            profile: OutputProfile::GrayGamma22,
        };
        let cancel = AtomicBool::new(false);
        let level0_only = Renderer::new(scan.level0_only(), Arc::new(TileCache::new(64 * MIB)));
        export(
            &level0_only,
            &scan,
            &doc,
            &spec,
            None,
            &dest,
            Destination::Absent,
            &mem,
            &progress(&cancel),
        )
        .unwrap();
        let (image, _) = peek_meta(&dest).unwrap();
        assert_eq!(
            image.channels,
            Channels::Gray,
            "{name}: the export is not grey"
        );
        assert_eq!(
            whole_file_hash(&path),
            before,
            "{name}: the sample was changed"
        );
    }
}
