//! Rasters, the pyramid, loading a scan, fingerprints and the memory ledger.
//!
//! Every test has its own `ScanMemory`, so none depends on the machine's RAM.
//! No fixture here has an LZW strip above `LARGE_STRIP_BYTES`: the strip gate
//! is process-wide and is tested in its own binary (`strip_gate.rs`).

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, load, load_with, progress, write_file};
use pe_color::IccProfile;
use pe_engine::{
    EngineError, Linearizer, LoadHooks, Progress, Raster, Reservation, ScanHeader, ScanMemory,
    SourceFile, build_reduced, hash_source, hash_source_hooked, level_dims, load_scan,
    load_scan_hooked, peek_meta, quick_preview, quick_preview_from, reduced_bytes_needed,
    scan_budget, scan_bytes_needed,
};
use pe_io::{Channels, Compression, PageInfo, PageRole, SampleDepth, Samples, ScanMeta};
use pe_testkit::{Chan, Comp, Depth, Endian, PageSpec, Strips, hdri_raw, pattern, write_tiff};
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

fn page(width: u32, height: u32, depth: Depth, chan: Chan) -> Vec<u8> {
    let spec = PageSpec {
        strips: Strips::PerRow,
        ..PageSpec::new(width, height, depth, chan)
    };
    write_tiff(&[spec], Endian::Little)
}

fn want_u8(width: u32, height: u32, channels: u32) -> Vec<u8> {
    (0..height)
        .flat_map(|y| {
            (0..width)
                .flat_map(move |x| (0..channels).map(move |c| pattern(x, y, c, Depth::U8) as u8))
        })
        .collect()
}

fn want_u16(width: u32, height: u32, channels: u32) -> Vec<u16> {
    (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| (0..channels).map(move |c| pattern(x, y, c, Depth::U16)))
        })
        .collect()
}

/// A raster with the given samples, carved from a grant of exactly its size.
fn raster_u8(mem: &Arc<ScanMemory>, width: u32, height: u32, pixels: Vec<u8>) -> Raster {
    let mut grant = mem.reserve(pixels.len() as u64).unwrap();
    let mut raster = Raster::alloc(width, height, 1, SampleDepth::U8, &mut grant).unwrap();
    raster.samples = Samples::U8(pixels);
    raster
}

fn raster_u16(mem: &Arc<ScanMemory>, width: u32, height: u32, pixels: Vec<u16>) -> Raster {
    let mut grant = mem.reserve(pixels.len() as u64 * 2).unwrap();
    let mut raster = Raster::alloc(width, height, 1, SampleDepth::U16, &mut grant).unwrap();
    raster.samples = Samples::U16(pixels);
    raster
}

fn header(width: u32, height: u32, depth: SampleDepth, channels: Channels) -> ScanHeader {
    ScanHeader {
        image: PageInfo {
            index: 0,
            width,
            height,
            depth,
            channels,
            compression: Compression::None,
            role: PageRole::Image,
        },
        ir: None,
        meta: ScanMeta {
            icc: None,
            xmp: None,
            silverfast: None,
            dpi: None,
            software: None,
        },
    }
}

#[test]
fn level_dimensions() {
    assert_eq!(
        level_dims(4569, 3018),
        vec![
            (4569, 3018),
            (2285, 1509),
            (1143, 755),
            (572, 378),
            (286, 189)
        ]
    );
    let strip = level_dims(23651, 3021);
    assert_eq!(strip.len(), 7);
    assert_eq!(strip[0], (23651, 3021));
    assert_eq!(strip[6], (370, 48));
    // The stop is at the first level whose longer side is at most 512.
    assert_eq!(level_dims(512, 512), vec![(512, 512)]);
    assert_eq!(level_dims(513, 2), vec![(513, 2), (257, 1)]);
    assert_eq!(level_dims(1, 1), vec![(1, 1)]);
}

#[test]
fn tiny_image_has_one_level() {
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    for (width, height) in [(1, 1), (300, 200)] {
        let path = write_file(
            dir.path(),
            "tiny.tif",
            &page(width, height, Depth::U8, Chan::Rgb),
        );
        let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
        assert_eq!(scan.level_count(), 1);
        assert!(scan.reduced.levels.is_empty());
        assert!(Arc::ptr_eq(&scan.smallest_level(), &scan.level0));
        assert_eq!((scan.level(0).width, scan.level(0).height), (width, height));
        assert_eq!(scan.level_for_zoom(0.01), 0);
    }
}

#[test]
fn downsample_is_linear_light() {
    // The 2×2 checkerboard [0, 255, 255, 0], repeated 512 times across: a
    // 2×2 image by itself has no reduced level to look at.
    let mem = ScanMemory::new(MIB);
    let pixels: Vec<u8> = (0..2u32)
        .flat_map(|y| (0..1024u32).map(move |x| if (x + y) % 2 == 1 { 255 } else { 0 }))
        .collect();
    let level0 = raster_u8(&mem, 1024, 2, pixels);
    let lin = Linearizer::from_profile(&IccProfile::srgb());
    assert!(!lin.is_identity());
    let grant = mem
        .reserve(reduced_bytes_needed(1024, 2, 1, SampleDepth::U8).unwrap())
        .unwrap();
    let cancel = AtomicBool::new(false);
    let reduced = build_reduced(&level0, &lin, 7, grant, &progress(&cancel)).unwrap();
    assert_eq!(reduced.built_for, 7);
    assert_eq!(reduced.levels.len(), 1);
    let level1 = &reduced.levels[0];
    assert_eq!((level1.width, level1.height, level1.channels), (512, 1, 1));
    let Samples::U8(got) = &level1.samples else {
        panic!("level 1 is not 8-bit");
    };
    assert_eq!(got.len(), 512);
    for &v in got {
        // A gamma-space average would give 128.
        assert!((187..=189).contains(&v), "level-1 pixel is {v}");
    }
    assert!(lin.table_lookups() > 0);
}

#[test]
fn table_path_keeps_flat_areas() {
    // Averaging four equal values through the tables gives the value back.
    // Exact on the Mac in 8 and 16 bits; one step is allowed for float
    // differences between systems (IH-15: this allowed 48 16-bit steps).
    let mem = ScanMemory::new(64 * MIB);
    let cancel = AtomicBool::new(false);
    for profile in [
        IccProfile::srgb(),
        IccProfile::gray_gamma22(),
        IccProfile::adobe_rgb(),
    ] {
        let lin = Linearizer::from_profile(&profile);
        assert!(!lin.is_identity(), "{}", profile.description());

        let pixels: Vec<u8> = (0..2)
            .flat_map(|_| (0..1024u32).map(|x| (x / 4) as u8))
            .collect();
        let level0 = raster_u8(&mem, 1024, 2, pixels);
        let grant = mem.reserve(512).unwrap();
        let reduced = build_reduced(&level0, &lin, 0, grant, &progress(&cancel)).unwrap();
        let Samples::U8(got) = &reduced.levels[0].samples else {
            panic!("not 8-bit");
        };
        for (x, &v) in got.iter().enumerate() {
            let want = (x / 2) as i32;
            assert!(
                (i32::from(v) - want).abs() <= 1,
                "{}: {v} for {want}",
                profile.description()
            );
        }

        let pixels: Vec<u16> = (0..2)
            .flat_map(|_| (0..1024u32).map(|x| (x / 2 * 128) as u16))
            .collect();
        let level0 = raster_u16(&mem, 1024, 2, pixels);
        let grant = mem.reserve(1024).unwrap();
        let reduced = build_reduced(&level0, &lin, 0, grant, &progress(&cancel)).unwrap();
        let Samples::U16(got) = &reduced.levels[0].samples else {
            panic!("not 16-bit");
        };
        for (x, &v) in got.iter().enumerate() {
            let want = (x * 128) as i32;
            assert!(
                (i32::from(v) - want).abs() <= 1,
                "{}: {v} for {want}",
                profile.description()
            );
        }
    }
}

#[test]
fn level_for_zoom_values() {
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    let path = write_file(
        dir.path(),
        "wide.tif",
        &page(4500, 300, Depth::U8, Chan::Gray),
    );
    let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
    assert_eq!(scan.level_count(), 5);
    for (zoom, level) in [(1.0, 0), (2.0, 0), (0.5, 1), (0.3, 1), (0.25, 2), (0.01, 4)] {
        assert_eq!(scan.level_for_zoom(zoom), level, "zoom {zoom}");
    }
    assert_eq!(scan.level_for_zoom(0.0), 4);
    assert_eq!(scan.level_for_zoom(f32::NAN), 0);
    let smallest = scan.smallest_level();
    assert_eq!((smallest.width, smallest.height), (282, 19));
    assert!(Arc::ptr_eq(&smallest, &scan.reduced.levels[3]));
    for (level, dims) in level_dims(4500, 300).into_iter().enumerate() {
        let raster = scan.level(level as u8);
        assert_eq!((raster.width, raster.height), dims);
        assert_eq!(raster.channels, 1);
        assert_eq!(raster.samples.len(), (dims.0 * dims.1) as usize);
    }
}

#[test]
fn load_hdri_fixture_has_ir() {
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    let path = write_file(dir.path(), "hdri.tif", &hdri_raw(600, 400));
    let reports = std::sync::Mutex::new(Vec::new());
    let report = |f: f32| reports.lock().unwrap().push(f);
    let cancel = AtomicBool::new(false);
    let p = Progress {
        report: &report,
        cancel: &cancel,
    };
    let scan = load_with(&path, &mem, &Linearizer::identity(), 99, &p).unwrap();

    assert_eq!(scan.path, path);
    let ir = scan.ir.as_ref().unwrap();
    assert_eq!((ir.width, ir.height, ir.channels), (600, 400, 1));
    assert_eq!(ir.samples, Samples::U16(want_u16(600, 400, 1)));
    assert_eq!(
        (scan.level0.width, scan.level0.height, scan.level0.channels),
        (600, 400, 3)
    );
    assert_eq!(scan.level0.samples, Samples::U16(want_u16(600, 400, 3)));
    assert_eq!(scan.level_count(), 2);
    assert_eq!(scan.reduced.built_for, 99);
    assert_eq!(scan.meta.software.as_deref(), Some("SilverFast 9.2.9"));
    assert!(scan.meta.silverfast.is_some());
    assert_eq!(
        scan.fingerprint.file_len,
        fs::metadata(&path).unwrap().len()
    );
    assert_eq!(
        (scan.fingerprint.width, scan.fingerprint.height),
        (600, 400)
    );
    assert_eq!(scan.source.len, scan.fingerprint.file_len);

    // Progress went forward and ended at 1.
    let reports = reports.into_inner().unwrap();
    assert!(reports.len() >= 3, "{reports:?}");
    assert!(reports.windows(2).all(|w| w[0] <= w[1]), "{reports:?}");
    assert!(reports.iter().all(|f| (0.0..=1.0).contains(f)));
    assert_eq!(reports.last(), Some(&1.0));
}

#[test]
fn cancel_stops_load() {
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    let path = write_file(dir.path(), "hdri.tif", &hdri_raw(600, 400));
    let cancel = AtomicBool::new(true);
    let got = load_with(&path, &mem, &Linearizer::identity(), 0, &progress(&cancel));
    assert!(
        matches!(got, Err(EngineError::Cancelled)),
        "{:?}",
        got.map(|s| s.id)
    );
    assert_eq!(mem.used(), 0);

    // Cancelled part-way through the rows: the same, and nothing is kept.
    let cancel = AtomicBool::new(false);
    let mut src = SourceFile::open(&path).unwrap();
    let opened = src.stamp().unwrap();
    let needed = scan_bytes_needed(&src.header().unwrap()).unwrap();
    let grant = mem.reserve(needed).unwrap();
    let after_band = |_: u32| cancel.store(true, Ordering::SeqCst);
    let hooks = LoadHooks {
        after_band: Some(&after_band),
        ..LoadHooks::default()
    };
    let got = load_scan_hooked(
        &mut src,
        opened,
        &Linearizer::identity(),
        0,
        grant,
        &progress(&cancel),
        &hooks,
    );
    assert!(matches!(got, Err(EngineError::Cancelled)));
    assert_eq!(mem.used(), 0);

    // Cancelling a rebuild.
    let cancel = AtomicBool::new(false);
    let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
    let before = mem.used();
    let grant = mem
        .reserve(reduced_bytes_needed(600, 400, 3, SampleDepth::U16).unwrap())
        .unwrap();
    cancel.store(true, Ordering::SeqCst);
    let got = build_reduced(
        &scan.level0,
        &Linearizer::identity(),
        0,
        grant,
        &progress(&cancel),
    );
    assert!(matches!(got, Err(EngineError::Cancelled)));
    assert_eq!(mem.used(), before);
}

fn fingerprint_of(path: &Path) -> pe_engine::Fingerprint {
    SourceFile::open(path).unwrap().fingerprint(10, 20).unwrap()
}

fn flip_byte(path: &Path, at: u64) {
    use std::io::Read;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    let mut byte = [0u8];
    file.seek(SeekFrom::Start(at)).unwrap();
    file.read_exact(&mut byte).unwrap();
    byte[0] ^= 0x40;
    file.seek(SeekFrom::Start(at)).unwrap();
    file.write_all(&byte).unwrap();
}

/// Deterministic noise; no two test runs differ.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut out = Vec::with_capacity(len + 8);
    while out.len() < len {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.extend_from_slice(&state.to_le_bytes());
    }
    out.truncate(len);
    out
}

#[test]
fn fingerprint_changes_when_bytes_change() {
    let dir = tempfile::tempdir().unwrap();
    // Shorter than 4 MiB (hashed whole), and longer (sampled).
    for len in [300_000usize, 6 * MIB as usize + 123] {
        let path = write_file(dir.path(), "f.bin", &noise(len));
        let first = fingerprint_of(&path);
        assert_eq!(first.file_len, len as u64);
        assert_eq!((first.width, first.height), (10, 20));
        assert_eq!(first.sample_hash.len(), 64);
        assert_eq!(fingerprint_of(&path), first);

        flip_byte(&path, 70_000);
        let second = fingerprint_of(&path);
        assert_ne!(second.sample_hash, first.sample_hash);
        assert_eq!(second.file_len, first.file_len);

        // The last byte counts too.
        flip_byte(&path, len as u64 - 1);
        assert_ne!(fingerprint_of(&path).sample_hash, second.sample_hash);
    }
    // A short file's fingerprint is the hash of all of it.
    let bytes = noise(1000);
    let path = write_file(dir.path(), "short.bin", &bytes);
    assert_eq!(
        fingerprint_of(&path).sample_hash,
        blake3::hash(&bytes).to_hex().to_string()
    );
}

#[test]
fn fingerprint_samples_the_middle() {
    const KIB64: u64 = 64 * 1024;
    let dir = tempfile::tempdir().unwrap();
    let len = 40 * MIB;
    let path = write_file(dir.path(), "big.bin", &noise(len as usize));
    let original = fingerprint_of(&path);
    let cancel = AtomicBool::new(false);
    let stamp = |path: &Path| SourceFile::open(path).unwrap().stamp().unwrap();
    let whole = hash_source(&path, stamp(&path), &cancel).unwrap().unwrap();

    let middle_len = len - 2 * MIB;
    let start = |i: u64| MIB + i * (middle_len - KIB64) / 31;
    assert_eq!(
        start(31) + KIB64,
        len - MIB,
        "the last block ends where the last MiB begins"
    );
    for i in 0..32 {
        // First, last and an inner byte of the block, in turn.
        let at = start(i) + [0, KIB64 - 1, 12_345][(i % 3) as usize];
        flip_byte(&path, at);
        assert_ne!(
            fingerprint_of(&path).sample_hash,
            original.sample_hash,
            "block {i} (byte {at}) is not sampled"
        );
        flip_byte(&path, at);
        assert_eq!(fingerprint_of(&path), original);
    }

    // A byte in a gap between two blocks is not seen by the fingerprint.
    // This is its stated limit; the whole-file hash does see it.
    for gap in [start(0) + KIB64, start(1) - 1, start(17) + KIB64 + 1000] {
        assert!(
            gap >= start(0) + KIB64 && (0..32).all(|i| gap < start(i) || gap >= start(i) + KIB64)
        );
        flip_byte(&path, gap);
        assert_eq!(fingerprint_of(&path).sample_hash, original.sample_hash);
        let changed = hash_source(&path, stamp(&path), &cancel).unwrap().unwrap();
        assert_ne!(changed, whole);
        flip_byte(&path, gap);
    }
    assert_eq!(
        hash_source(&path, stamp(&path), &cancel).unwrap().unwrap(),
        whole
    );
}

#[test]
fn ledger_counts_and_releases() {
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    assert_eq!(mem.budget(), 64 * MIB);
    let (width, height) = (1300u32, 900u32);
    let path = write_file(dir.path(), "hdri.tif", &hdri_raw(width, height));

    // Worked out here from `level_dims`, not taken from the engine.
    let dims = level_dims(width, height);
    assert_eq!(dims, vec![(1300, 900), (650, 450), (325, 225)]);
    let level0_bytes = 1300 * 900 * 3 * 2u64;
    let reduced_bytes: u64 = dims[1..]
        .iter()
        .map(|&(w, h)| u64::from(w) * u64::from(h) * 3 * 2)
        .sum();
    assert_eq!(reduced_bytes, (650 * 450 + 325 * 225) * 6);
    let ir_bytes = 1300 * 900 * 2u64;
    let all = level0_bytes + reduced_bytes + ir_bytes;
    assert_eq!(all, 7_020_000 + 2_193_750 + 2_340_000);

    let head = SourceFile::open(&path).unwrap().header().unwrap();
    assert_eq!(scan_bytes_needed(&head), Some(all));
    assert_eq!(
        reduced_bytes_needed(width, height, 3, SampleDepth::U16),
        Some(reduced_bytes)
    );

    let lin = Linearizer::identity();
    let scan = load(&path, &mem, &lin).unwrap();
    assert_eq!(mem.used(), all);
    assert_eq!(scan.reduced.levels.len(), 2);

    // A second load is a second set of buffers, with its own id.
    let again = load(&path, &mem, &lin).unwrap();
    assert_ne!(again.id, scan.id);
    assert_eq!(mem.used(), 2 * all);
    drop(again);
    assert_eq!(mem.used(), all);

    // Clones and the export view share everything.
    let clone = scan.clone();
    assert_eq!(clone.id, scan.id);
    assert!(Arc::ptr_eq(&clone.level0, &scan.level0));
    let for_export = scan.level0_only();
    assert_eq!(for_export.id, scan.id);
    assert!(Arc::ptr_eq(&for_export.level0, &scan.level0));
    assert!(for_export.ir.is_none());
    assert_eq!(for_export.level_count(), 1);
    assert_eq!(for_export.fingerprint, scan.fingerprint);
    assert_eq!(mem.used(), all);

    // A rebuild adds its new reduced levels and nothing else.
    let cancel = AtomicBool::new(false);
    let grant = mem.reserve(reduced_bytes).unwrap();
    assert_eq!(mem.used(), all + reduced_bytes);
    let reduced = build_reduced(&scan.level0, &lin, 5, grant, &progress(&cancel)).unwrap();
    let rebuilt = scan.with_reduced(reduced);
    assert_eq!(rebuilt.id, scan.id);
    assert_eq!(rebuilt.reduced.built_for, 5);
    assert!(Arc::ptr_eq(&rebuilt.level0, &scan.level0));
    assert!(Arc::ptr_eq(
        rebuilt.ir.as_ref().unwrap(),
        scan.ir.as_ref().unwrap()
    ));
    assert!(!Arc::ptr_eq(
        &rebuilt.reduced.levels[0],
        &scan.reduced.levels[0]
    ));
    assert_eq!(
        rebuilt.reduced.levels[0].samples,
        scan.reduced.levels[0].samples
    );
    assert_eq!(mem.used(), all + reduced_bytes);

    // Bytes come back only when a buffer is really gone.
    drop(scan);
    drop(clone);
    // The first reduced levels are gone; level 0 and IR live on in `rebuilt`.
    assert_eq!(mem.used(), all);
    drop(rebuilt);
    // The export view still holds level 0.
    assert_eq!(mem.used(), level0_bytes);
    drop(for_export);
    assert_eq!(mem.used(), 0);
}

#[test]
fn reserve_refuses_past_the_budget() {
    let mem = ScanMemory::new(16 * MIB);
    // 3000×2000 RGB 16-bit: level 0 is 36 MB, the reduced levels
    // (1500×1000, 750×500, 375×250) another 11.8 MB.
    let head = header(3000, 2000, SampleDepth::U16, Channels::Rgb);
    let needed = scan_bytes_needed(&head).unwrap();
    assert_eq!(needed, 36_000_000 + (1_500_000 + 375_000 + 93_750) * 6);
    assert!(mem.reserve(needed).is_none());
    assert!(!mem.could_ever_fit(needed));
    assert_eq!(mem.used(), 0);
    assert!(mem.could_ever_fit(16 * MIB));
    assert!(!mem.could_ever_fit(16 * MIB + 1));

    // What is free now is what counts, not what will be.
    let most = mem.reserve(16 * MIB - 10).unwrap();
    assert!(mem.reserve(11).is_none());
    assert_eq!(mem.used(), 16 * MIB - 10);
    let rest = mem.reserve(10).unwrap();
    assert!(mem.reserve(1).is_none());
    drop(most);
    assert_eq!(mem.used(), 10);
    drop(rest);
    assert_eq!(mem.used(), 0);

    // Sizes that do not fit in 64 bits are refused by arithmetic, not by luck.
    let huge = header(u32::MAX, u32::MAX, SampleDepth::U16, Channels::Rgb);
    assert_eq!(scan_bytes_needed(&huge), None);
    assert_eq!(
        reduced_bytes_needed(u32::MAX, u32::MAX, 3, SampleDepth::U16),
        None
    );
    assert_eq!(scan_budget(8 << 30), 2 << 30);

    // A raster is refused when its grant is too small, before it allocates.
    let mut small = mem.reserve(1000).unwrap();
    let got = Raster::alloc(100, 10, 1, SampleDepth::U16, &mut small);
    assert!(matches!(got, Err(EngineError::TooLarge { .. })));
    let got = Raster::alloc(u32::MAX, u32::MAX, 3, SampleDepth::U16, &mut small);
    assert!(matches!(got, Err(EngineError::TooLarge { .. })));
    assert_eq!(small.bytes(), 1000);
    drop(small);

    // A load whose grant is one byte short is refused before any pixel is read.
    let dir = tempfile::tempdir().unwrap();
    let path = write_file(dir.path(), "hdri.tif", &hdri_raw(700, 600));
    let mut src = SourceFile::open(&path).unwrap();
    let opened = src.stamp().unwrap();
    let needed = scan_bytes_needed(&src.header().unwrap()).unwrap();
    let grant = mem.reserve(needed - 1).unwrap();
    let bands = AtomicU32::new(0);
    let after_band = |_: u32| {
        bands.fetch_add(1, Ordering::SeqCst);
    };
    let hooks = LoadHooks {
        after_band: Some(&after_band),
        ..LoadHooks::default()
    };
    let cancel = AtomicBool::new(false);
    let got = load_scan_hooked(
        &mut src,
        opened,
        &Linearizer::identity(),
        0,
        grant,
        &progress(&cancel),
        &hooks,
    );
    match got {
        Err(EngineError::TooLarge { needed_mb }) => assert_eq!(needed_mb, needed.div_ceil(MIB)),
        other => panic!("{:?}", other.map(|s| s.id)),
    }
    assert_eq!(bands.load(Ordering::SeqCst), 0, "rows were read");
    assert_eq!(mem.used(), 0);
}

#[test]
fn grant_is_all_or_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    let path = write_file(dir.path(), "hdri.tif", &hdri_raw(700, 600));
    let mut src = SourceFile::open(&path).unwrap();
    let opened = src.stamp().unwrap();
    let needed = scan_bytes_needed(&src.header().unwrap()).unwrap();
    let grant = mem.reserve(needed).unwrap();
    assert_eq!(grant.bytes(), needed);
    assert_eq!(mem.used(), needed);
    let cancel = AtomicBool::new(false);
    let scan = load_scan(
        &mut src,
        opened,
        &Linearizer::identity(),
        0,
        grant,
        &progress(&cancel),
    )
    .unwrap();
    // Nothing of the grant was left over to give back: the buffers hold it all.
    assert_eq!(mem.used(), needed);
    drop(scan);
    assert_eq!(mem.used(), 0);

    // Carving a grant up.
    let mut grant: Reservation = mem.reserve(100).unwrap();
    let first = grant.take(60).unwrap();
    assert_eq!((first.bytes(), grant.bytes()), (60, 40));
    assert!(grant.take(41).is_none());
    assert_eq!(grant.bytes(), 40);
    let second = grant.take(40).unwrap();
    assert_eq!(grant.bytes(), 0);
    assert!(grant.take(1).is_none());
    assert!(grant.take(0).is_some());
    assert_eq!(mem.used(), 100);
    // A part gives back its own bytes and no more.
    drop(first);
    assert_eq!(mem.used(), 40);
    drop(grant);
    assert_eq!(mem.used(), 40);
    drop(second);
    assert_eq!(mem.used(), 0);

    // A raster holds its part for as long as it lives.
    let mut grant = mem.reserve(1000).unwrap();
    let raster = Raster::alloc(10, 10, 3, SampleDepth::U16, &mut grant).unwrap();
    assert_eq!(grant.bytes(), 400);
    assert_eq!(raster.samples, Samples::U16(vec![0; 300]));
    drop(grant);
    assert_eq!(mem.used(), 600);
    drop(raster);
    assert_eq!(mem.used(), 0);
}

#[test]
fn linear_profile_takes_the_identity_path() {
    let mem = ScanMemory::new(MIB);
    let cancel = AtomicBool::new(false);
    for profile in [IccProfile::linear_adobe_rgb(), IccProfile::linear_gray()] {
        let lin = Linearizer::from_profile(&profile);
        assert!(lin.is_identity(), "{}", profile.description());
        // The block [0, 65535, 65535, 0], repeated across.
        let pixels: Vec<u16> = (0..2u32)
            .flat_map(|y| (0..1024u32).map(move |x| if (x + y) % 2 == 1 { 65535 } else { 0 }))
            .collect();
        let level0 = raster_u16(&mem, 1024, 2, pixels);
        let grant = mem.reserve(1024).unwrap();
        let reduced = build_reduced(&level0, &lin, 0, grant, &progress(&cancel)).unwrap();
        let Samples::U16(got) = &reduced.levels[0].samples else {
            panic!("not 16-bit");
        };
        assert_eq!(got.len(), 512);
        for &v in got {
            assert!((32767..=32769).contains(&v), "level-1 pixel is {v}");
        }
        assert_eq!(lin.table_lookups(), 0);
    }
    assert!(Linearizer::identity().is_identity());
}

#[test]
fn edges_average_what_exists() {
    // 1025×3: the last column and the last row have no partner.
    let mem = ScanMemory::new(MIB);
    let cancel = AtomicBool::new(false);
    let pixels: Vec<u8> = (0..3u32)
        .flat_map(|y| (0..1025u32).map(move |x| ((x + y * 10) % 200) as u8))
        .collect();
    let level0 = raster_u8(&mem, 1025, 3, pixels.clone());
    // 513×2, and then 257×1.
    let needed = reduced_bytes_needed(1025, 3, 1, SampleDepth::U8).unwrap();
    assert_eq!(needed, 513 * 2 + 257);
    let grant = mem.reserve(needed).unwrap();
    let reduced = build_reduced(
        &level0,
        &Linearizer::identity(),
        0,
        grant,
        &progress(&cancel),
    )
    .unwrap();
    let level1 = &reduced.levels[0];
    assert_eq!((level1.width, level1.height), (513, 2));
    let Samples::U8(got) = &level1.samples else {
        panic!("not 8-bit");
    };
    let at = |x: u32, y: u32| u32::from(pixels[(y * 1025 + x) as usize]);
    // Four pixels, rounded to nearest.
    assert_eq!(
        u32::from(got[0]),
        (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4
    );
    // Last column of the first row: two pixels, one above the other.
    assert_eq!(u32::from(got[512]), (at(1024, 0) + at(1024, 1)).div_ceil(2));
    // Last row: two pixels side by side.
    assert_eq!(u32::from(got[513 + 5]), (at(10, 2) + at(11, 2)).div_ceil(2));
    // The corner: one pixel.
    assert_eq!(u32::from(got[513 + 512]), at(1024, 2));
}

#[test]
fn rebuild_reads_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    let spec = PageSpec {
        comp: Comp::LzwPredictor2,
        strips: Strips::Rows(64),
        ..PageSpec::new(1100, 700, Depth::U8, Chan::Rgb)
    };
    let path = write_file(dir.path(), "scan.tif", &write_tiff(&[spec], Endian::Big));
    let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
    assert_eq!(scan.level0.samples, Samples::U8(want_u8(1100, 700, 3)));
    fs::remove_file(&path).unwrap();
    assert!(!path.exists());

    let lin = Linearizer::from_profile(&IccProfile::srgb());
    let cancel = AtomicBool::new(false);
    let grant = mem
        .reserve(reduced_bytes_needed(1100, 700, 3, SampleDepth::U8).unwrap())
        .unwrap();
    let reduced = build_reduced(&scan.level0, &lin, 42, grant, &progress(&cancel)).unwrap();
    assert_eq!(reduced.levels.len(), 2);
    let rebuilt = scan.with_reduced(reduced);
    assert!(Arc::ptr_eq(&rebuilt.level0, &scan.level0));
    assert_eq!(rebuilt.reduced.built_for, 42);
    assert_eq!(rebuilt.level_count(), 3);
    assert_ne!(
        rebuilt.reduced.levels[0].samples,
        scan.reduced.levels[0].samples
    );

    // A grant that is too small is the ledger's refusal, and nothing is kept.
    let before = mem.used();
    let grant = mem
        .reserve(reduced_bytes_needed(1100, 700, 3, SampleDepth::U8).unwrap() - 1)
        .unwrap();
    let got = build_reduced(&scan.level0, &lin, 42, grant, &progress(&cancel));
    assert!(matches!(got, Err(EngineError::TooLarge { .. })));
    assert_eq!(mem.used(), before);
}

#[test]
fn replaced_file_is_not_mixed() {
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    let path = write_file(
        dir.path(),
        "scan.tif",
        &page(700, 300, Depth::U8, Chan::Rgb),
    );
    let other = write_file(
        dir.path(),
        "other.tif",
        &page(320, 640, Depth::U16, Chan::Gray),
    );

    let mut src = SourceFile::open(&path).unwrap();
    let opened = src.stamp().unwrap();
    let head = src.header().unwrap();
    assert_eq!((head.image.width, head.image.height), (700, 300));
    let before = src.fingerprint(700, 300).unwrap();

    // Another scan takes the path while the first is open.
    if let Err(refused) = fs::rename(&other, &path) {
        // Some systems do not let an open file be replaced. Then there is
        // nothing to mix up: the path still holds the file that was opened.
        println!("the rename was refused: {refused}");
        assert!(other.exists());
        let now = SourceFile::open(&path).unwrap().stamp().unwrap();
        assert_eq!(now, opened);
    } else {
        let mut now = SourceFile::open(&path).unwrap();
        let replaced = now.header().unwrap().image;
        assert_eq!((replaced.width, replaced.height), (320, 640));
        if opened.file_id.is_some() {
            assert_ne!(now.stamp().unwrap().file_id, opened.file_id);
        }
        // The path no longer leads to the file that was hashed.
        let cancel = AtomicBool::new(false);
        let got = hash_source(&path, opened, &cancel);
        assert!(matches!(got, Err(EngineError::SourceChanged)), "{got:?}");
    }

    // The handle is still on the original, whatever the path now holds.
    assert_eq!(src.stamp().unwrap(), opened);
    assert_eq!(src.fingerprint(700, 300).unwrap(), before);
    let needed = scan_bytes_needed(&head).unwrap();
    let grant = mem.reserve(needed).unwrap();
    let cancel = AtomicBool::new(false);
    let scan = load_scan(
        &mut src,
        opened,
        &Linearizer::identity(),
        0,
        grant,
        &progress(&cancel),
    )
    .unwrap();
    assert_eq!(
        (scan.level0.width, scan.level0.height, scan.level0.channels),
        (700, 300, 3)
    );
    assert_eq!(scan.level0.samples, Samples::U8(want_u8(700, 300, 3)));
    assert_eq!(scan.fingerprint, before);
    assert_eq!(scan.source, opened);
}

#[test]
fn in_place_change_during_load_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    // 700 rows: three bands of 256 rows.
    let bytes = page(500, 700, Depth::U8, Chan::Rgb);

    type Change = fn(&Path);
    let append: Change = |path| {
        let mut file = OpenOptions::new().append(true).open(path).unwrap();
        file.write_all(&[0u8; 100]).unwrap();
    };
    let rewrite: Change = |path| {
        // One byte of the last row, which has not been read yet; and the
        // modified time put forward, as any real writer's would be.
        let len = fs::metadata(path).unwrap().len();
        flip_byte(path, len - 10);
        let file = OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() + Duration::from_secs(10))
            .unwrap();
    };
    let nothing: Change = |_| {};

    for (name, change, changed) in [
        ("append", append, true),
        ("rewrite", rewrite, true),
        ("nothing", nothing, false),
    ] {
        let path = write_file(dir.path(), "scan.tif", &bytes);
        let mut src = SourceFile::open(&path).unwrap();
        let opened = src.stamp().unwrap();
        let needed = scan_bytes_needed(&src.header().unwrap()).unwrap();
        let grant = mem.reserve(needed).unwrap();
        let bands = AtomicU32::new(0);
        let after_band = |rows_done: u32| {
            // Between the first band and the second.
            if bands.fetch_add(1, Ordering::SeqCst) == 0 {
                assert_eq!(rows_done, 256);
                change(&path);
            }
        };
        let hooks = LoadHooks {
            after_band: Some(&after_band),
            ..LoadHooks::default()
        };
        let cancel = AtomicBool::new(false);
        let got = load_scan_hooked(
            &mut src,
            opened,
            &Linearizer::identity(),
            0,
            grant,
            &progress(&cancel),
            &hooks,
        );
        assert_eq!(bands.load(Ordering::SeqCst), 3, "{name}");
        if changed {
            assert!(
                matches!(got, Err(EngineError::SourceChanged)),
                "{name}: {:?}",
                got.map(|s| s.id)
            );
            assert_eq!(mem.used(), 0, "{name}");
        } else {
            assert_eq!(
                got.unwrap().level0.samples,
                Samples::U8(want_u8(500, 700, 3))
            );
        }
    }
}

#[test]
fn hash_source_is_bound_to_its_source() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = noise(3 * MIB as usize + 4567);
    let path = write_file(dir.path(), "scan.bin", &bytes);
    let stamp = SourceFile::open(&path).unwrap().stamp().unwrap();
    assert_eq!(stamp.len, bytes.len() as u64);
    assert!(stamp.modified_ms.is_some());
    let cancel = AtomicBool::new(false);

    let first = hash_source(&path, stamp, &cancel).unwrap().unwrap();
    assert_eq!(first, blake3::hash(&bytes).to_hex().to_string());
    assert_eq!(hash_source(&path, stamp, &cancel).unwrap().unwrap(), first);

    // A stamp that is not this file's.
    let mut other_time = stamp;
    other_time.modified_ms = stamp.modified_ms.map(|ms| ms + 2000);
    let got = hash_source(&path, other_time, &cancel);
    assert!(matches!(got, Err(EngineError::SourceChanged)), "{got:?}");

    let mut other_file = stamp;
    other_file.file_id = Some(match stamp.file_id {
        Some((volume, index)) => (volume, index.wrapping_add(1)),
        None => (1, 1),
    });
    let got = hash_source(&path, other_file, &cancel);
    assert!(matches!(got, Err(EngineError::SourceChanged)), "{got:?}");

    let mut other_len = stamp;
    other_len.len += 1;
    let got = hash_source(&path, other_len, &cancel);
    assert!(matches!(got, Err(EngineError::SourceChanged)), "{got:?}");

    // Cancelled: no answer, and no error.
    let cancelled = AtomicBool::new(true);
    assert!(matches!(hash_source(&path, stamp, &cancelled), Ok(None)));

    // The file grows after the first block has been hashed.
    let blocks = AtomicU32::new(0);
    let after_block = |_: u64| {
        if blocks.fetch_add(1, Ordering::SeqCst) == 0 {
            let mut file = OpenOptions::new().append(true).open(&path).unwrap();
            file.write_all(b"more").unwrap();
        }
    };
    let got = hash_source_hooked(&path, stamp, &cancel, &after_block);
    assert!(matches!(got, Err(EngineError::SourceChanged)), "{got:?}");
    assert!(blocks.load(Ordering::SeqCst) >= 3, "hashed in 1 MiB blocks");
}

#[test]
fn peek_meta_reads_the_header() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_file(dir.path(), "hdri.tif", &hdri_raw(600, 400));
    let (image, meta) = peek_meta(&path).unwrap();
    assert_eq!((image.width, image.height), (600, 400));
    assert_eq!(image.depth, SampleDepth::U16);
    assert_eq!(image.channels, Channels::Rgb);
    assert_eq!(image.role, PageRole::Image);
    assert_eq!(meta.software.as_deref(), Some("SilverFast 9.2.9"));

    let missing = peek_meta(&dir.path().join("none.tif"));
    assert!(matches!(missing, Err(EngineError::Io(_))));
    let junk = write_file(dir.path(), "junk.tif", b"not a tiff at all");
    assert!(matches!(peek_meta(&junk), Err(EngineError::Io(_))));
}

#[test]
fn quick_preview_is_small_rgba() {
    let dir = tempfile::tempdir().unwrap();

    // With a thumbnail page: that page is used (200×133 here).
    let path = write_file(dir.path(), "hdri.tif", &hdri_raw(600, 400));
    let (w, h, rgba) = quick_preview(&path, &IccProfile::linear_adobe_rgb(), 256).unwrap();
    assert_eq!((w, h), (200, 133));
    assert_eq!(rgba.len(), 200 * 133 * 4);
    assert!(rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    // And reduced further when it is still too big.
    let (w, h, rgba) = quick_preview(&path, &IccProfile::linear_adobe_rgb(), 64).unwrap();
    assert_eq!((w, h), (50, 34));
    assert_eq!(rgba.len(), 50 * 34 * 4);

    // Without one: the image page, every n-th row and column.
    let path = write_file(
        dir.path(),
        "plain.tif",
        &page(1000, 500, Depth::U8, Chan::Rgb),
    );
    let (w, h, rgba) = quick_preview(&path, &IccProfile::srgb(), 256).unwrap();
    assert_eq!((w, h), (250, 125));
    // sRGB in, sRGB out: the sampled pixels come through (to rounding).
    for (ox, oy) in [(0u32, 0u32), (17, 3), (249, 124)] {
        let px = &rgba[((oy * 250 + ox) * 4) as usize..][..4];
        for c in 0..3 {
            let want = i32::from(pattern(ox * 4, oy * 4, c, Depth::U8));
            assert!(
                (i32::from(px[c as usize]) - want).abs() <= 1,
                "{px:?} at {ox},{oy}"
            );
        }
    }

    // Grey scans come out as grey RGBA.
    let path = write_file(
        dir.path(),
        "grey.tif",
        &page(300, 900, Depth::U16, Chan::Gray),
    );
    let (w, h, rgba) = quick_preview(&path, &IccProfile::gray_gamma22(), 300).unwrap();
    assert_eq!((w, h), (100, 300));
    // Exactly grey: the conversion makes the three channels equal and they
    // share one dither value (IH-15: this allowed them a step apart).
    assert!(
        rgba.as_chunks::<4>()
            .0
            .iter()
            .all(|px| px[0] == px[1] && px[1] == px[2] && px[3] == 255)
    );
    // Not a blank: the pattern's range of greys is there.
    let reds = rgba.as_chunks::<4>().0.iter().map(|px| px[0]);
    assert!(reds.clone().max().unwrap() > 200 && reds.min().unwrap() < 20);
    // A profile of the wrong kind is not an error for a preview.
    assert!(quick_preview(&path, &IccProfile::srgb(), 300).is_ok());
}

/// A reader that counts the bytes it hands out.
struct Counting<R> {
    inner: R,
    bytes: Arc<AtomicU64>,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.bytes.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl<R: Seek> Seek for Counting<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

#[test]
fn quick_preview_reads_little() {
    // 3000 × 2000, RGB, 16 bits, one uncompressed strip per row: 36 MB of
    // pixels, of which a 256-pixel preview needs every 12th row.
    let bytes = page(3000, 2000, Depth::U16, Chan::Rgb);
    assert!(bytes.len() > 36_000_000);
    let counted = Arc::new(AtomicU64::new(0));
    let reader = Counting {
        inner: Cursor::new(bytes),
        bytes: Arc::clone(&counted),
    };
    let (w, h, rgba) = quick_preview_from(reader, &IccProfile::srgb(), 256).unwrap();
    assert_eq!((w, h), (250, 167));
    assert_eq!(rgba.len(), 250 * 167 * 4);
    let read = counted.load(Ordering::Relaxed);
    assert!(read < 8 * MIB, "read {read} bytes of a 36 MB file");
}

#[test]
fn a_scan_rewritten_larger_says_it_changed_not_that_memory_ran_out() {
    // IH-12: granted for the file as it was opened, then rewritten larger in
    // place before the load. The grant is now too small, but the true
    // reason is that the file changed.
    let dir = tempfile::tempdir().unwrap();
    let mem = ScanMemory::new(64 * MIB);
    let path = write_file(dir.path(), "scan.tif", &hdri_raw(100, 80));
    let mut src = SourceFile::open(&path).unwrap();
    let opened = src.stamp().unwrap();
    let needed = scan_bytes_needed(&src.header().unwrap()).unwrap();
    let grant = mem.reserve(needed).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&path)
        .unwrap()
        .write_all(&hdri_raw(300, 240))
        .unwrap();
    let cancel = AtomicBool::new(false);
    let got = load_scan(
        &mut src,
        opened,
        &Linearizer::identity(),
        0,
        grant,
        &progress(&cancel),
    );
    assert!(
        matches!(got, Err(EngineError::SourceChanged)),
        "{:?}",
        got.map(|s| s.id)
    );
    assert_eq!(mem.used(), 0);
}
