//! Real-sample smoke test: every scan under `samples/` opens and loads, is
//! what the plan's table says it is, and is left byte for byte as it was.
//!
//! The samples are the owner's photographs and are not in the repository.
//! Without them (as in CI) this test prints a note and passes. Set
//! `PE_SAMPLES` to use a folder other than `samples/` at the workspace root.

#![allow(clippy::unwrap_used)]

mod common;

use common::load;
use pe_engine::{Linearizer, ScanMemory, SourceFile, level_dims, peek_meta, scan_bytes_needed};
use pe_io::{Channels, PageRole, SampleDepth, TiffSource};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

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
}

/// What the table says about the sample in `folder` called `name`; `None`
/// for a file the table does not cover.
fn expected(folder: &str, name: &str) -> Option<Expected> {
    use Channels::{Gray, Rgb};
    use SampleDepth::{U8, U16};
    let row = |channels, depth, size, thumbnails, infrared| {
        Some(Expected {
            channels,
            depth,
            size,
            thumbnails,
            infrared,
        })
    };
    let none = Thumbnails::Exactly(0);
    match (folder, name) {
        ("35mm-colour", "64_Bit_HDRi_RAW.tif") => {
            row(Rgb, U16, Some((4569, 3018)), Thumbnails::Exactly(1), true)
        }
        ("35mm-colour", "Few.tif" | "Lots.tif") => row(Rgb, U8, None, none, false),
        ("35mm-colour", "Edited.tif") => row(Rgb, U16, Some((3000, 2186)), none, false),
        ("35mm-bw", "OK.tif" | "BAD_WITH_NEWTON.tif") => {
            row(Gray, U8, None, Thumbnails::Exactly(1), false)
        }
        ("35mm-bw", _) => row(Gray, U8, None, none, false),
        ("120-colour", "OK_WITH_NEWTON.tif") => row(Rgb, U8, Some((5445, 6793)), none, false),
        ("120-colour", "BAD.tif" | "EDITED.tif") => row(Rgb, U8, None, none, false),
        ("120-bw", _) => row(Gray, U8, None, none, false),
        // "Some two-page".
        ("souped-colour", _) => row(Rgb, U8, None, Thumbnails::AtMost(1), false),
        // The table lists no second page for the wide strip, but the file
        // has one: a 3427×437 reduced image, marked as such by SilverFast.
        ("souped-bw", _) => row(Gray, U8, Some((23651, 3021)), Thumbnails::Exactly(1), false),
        _ => None,
    }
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

        match expected(folder, name) {
            Some(want) => {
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
        println!(
            "ok  {shown}: {}×{} {:?} {:?}, {} page(s), {} levels",
            image.width,
            image.height,
            image.channels,
            image.depth,
            1 + thumbnails + infrared,
            dims.len()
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
