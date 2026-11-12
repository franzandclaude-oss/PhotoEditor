//! What a load really allocates, measured with a counting allocator: the
//! buffers the ledger granted, and nothing else of any size.
//!
//! In its own test binary because it replaces the global allocator. The
//! counter is process-wide and the test harness's own threads allocate and
//! free a little while a test measures, so no bound here is exact.

#![allow(clippy::unwrap_used)]

mod common;

use common::{progress, write_file};
use pe_color::IccProfile;
use pe_engine::{EngineError, Linearizer, ScanMemory, SourceFile, load_scan, scan_bytes_needed};
use pe_testkit::{Chan, Depth, Endian, PageSpec, Strips, write_tiff};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;

fn grew(by: usize) {
    let now = CURRENT.fetch_add(by, Ordering::SeqCst) + by;
    PEAK.fetch_max(now, Ordering::SeqCst);
}

// SAFETY: every call is passed straight to the system allocator; the
// counters are only bookkeeping.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        CURRENT.fetch_sub(layout.size(), Ordering::SeqCst);
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, layout, new_size) };
        if !q.is_null() {
            // Counted as the worst case: a move, with both blocks alive.
            grew(new_size);
            CURRENT.fetch_sub(layout.size(), Ordering::SeqCst);
        }
        q
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Runs `f` and returns the most memory that was allocated at any moment
/// during it, over what was already allocated when it started.
fn peak_during<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = CURRENT.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let out = f();
    (out, PEAK.load(Ordering::SeqCst).saturating_sub(before))
}

const MIB: usize = 1 << 20;

/// Allowed either way for what other threads do during a measurement.
const SLACK: usize = 64 * 1024;

static MEASURING: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    MEASURING.lock().unwrap_or_else(|e| e.into_inner())
}

/// 2000×1500 RGB 16-bit, one strip per row, with a 16-bit grey page that
/// the reader takes for the infrared channel: 18 MB + 6 MB.
fn fixture() -> Vec<u8> {
    pe_testkit::hdri_raw(2000, 1500)
}

#[test]
fn load_allocates_what_the_ledger_granted() {
    let _alone = alone();

    // The measurement itself works.
    let (buffer, peak) = peak_during(|| vec![1u8; 2 * MIB]);
    assert!(
        peak >= 2 * MIB - SLACK,
        "the counting allocator saw only {peak}"
    );
    drop(buffer);

    let dir = tempfile::tempdir().unwrap();
    let path = write_file(dir.path(), "scan.tif", &fixture());
    let mem = ScanMemory::new(256 << 20);
    // Averaging through tables, the slow path: still no whole-image floats.
    for lin in [
        Linearizer::identity(),
        Linearizer::from_profile(&IccProfile::srgb()),
    ] {
        // Warm the thread pool up, so that its start is not measured.
        rayon::join(|| (), || ());

        let mut src = SourceFile::open(&path).unwrap();
        let opened = src.stamp().unwrap();
        let needed = scan_bytes_needed(&src.header().unwrap()).unwrap();
        // Level 0, two reduced levels (1000×750, 500×375), the infrared page.
        assert_eq!(
            needed,
            2000 * 1500 * 6 + (1000 * 750 + 500 * 375) * 6 + 2000 * 1500 * 2
        );
        let needed_bytes = needed as usize;
        let grant = mem.reserve(needed).unwrap();
        let cancel = AtomicBool::new(false);
        let (scan, peak) =
            peak_during(|| load_scan(&mut src, opened, &lin, 0, grant, &progress(&cancel)));
        let scan = scan.unwrap();
        assert!(
            peak >= needed_bytes - SLACK,
            "{peak} bytes at peak for buffers of {needed_bytes}"
        );
        assert!(
            peak <= needed_bytes + 2 * MIB,
            "{peak} bytes at peak for buffers of {needed_bytes}"
        );
        assert_eq!(mem.used(), needed);
        drop(scan);
        assert_eq!(mem.used(), 0);
    }
}

#[test]
fn refused_load_allocates_nothing_large() {
    let _alone = alone();

    let dir = tempfile::tempdir().unwrap();
    let path = write_file(dir.path(), "scan.tif", &fixture());
    let mem = ScanMemory::new(256 << 20);
    let mut src = SourceFile::open(&path).unwrap();
    let opened = src.stamp().unwrap();
    let needed = scan_bytes_needed(&src.header().unwrap()).unwrap();
    let grant = mem.reserve(needed - 1).unwrap();
    let cancel = AtomicBool::new(false);
    let lin = Linearizer::identity();
    let (got, peak) =
        peak_during(|| load_scan(&mut src, opened, &lin, 0, grant, &progress(&cancel)));
    assert!(matches!(got, Err(EngineError::TooLarge { .. })));
    assert!(peak <= MIB, "a refused load allocated {peak} bytes");
    assert_eq!(mem.used(), 0);

    // A single uncompressed strip is not read whole either.
    let spec = PageSpec {
        strips: Strips::Single,
        ..PageSpec::new(3000, 2000, Depth::U8, Chan::Rgb)
    };
    let path = write_file(
        dir.path(),
        "single.tif",
        &write_tiff(&[spec], Endian::Little),
    );
    let mut src = SourceFile::open(&path).unwrap();
    let opened = src.stamp().unwrap();
    let needed = scan_bytes_needed(&src.header().unwrap()).unwrap();
    let grant = mem.reserve(needed).unwrap();
    let (got, peak) =
        peak_during(|| load_scan(&mut src, opened, &lin, 0, grant, &progress(&cancel)));
    let scan = got.unwrap();
    assert!(
        peak <= needed as usize + 2 * MIB,
        "{peak} bytes at peak for buffers of {needed}"
    );
    drop(scan);
}
