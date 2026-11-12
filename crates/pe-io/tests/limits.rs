//! Proof that hostile headers are refused before memory is allocated for
//! them. This lives in its own test binary because it replaces the global
//! allocator with a counting one, and holds a single test so nothing else
//! allocates while it measures.

#![allow(clippy::unwrap_used)]

mod common;

use pe_io::{IoError, TiffSource};
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};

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
            CURRENT.fetch_sub(layout.size(), Ordering::SeqCst);
            grew(new_size);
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

/// The counter is process-wide, and the test harness's own threads allocate
/// and free a little while a test measures. Lower bounds allow for this much.
const SLACK: usize = 64 * 1024;

#[test]
fn hostile_headers_allocate_almost_nothing() {
    // The measurement itself works: a 2 MiB buffer is seen.
    let (buffer, peak) = peak_during(|| vec![1u8; 2 * MIB]);
    assert!(
        peak >= 2 * MIB - SLACK,
        "the counting allocator saw only {peak}"
    );
    drop(buffer);

    let headers = [
        ("huge dimensions", common::hostile_huge_dimensions()),
        ("strip past the end", common::hostile_strip_past_end()),
        ("tiny LZW payload", common::hostile_lzw_tiny_payload()),
        ("oversized tag", common::oversized_xmp_tag()),
        (
            "LZW strip over 1 GiB",
            common::hostile_lzw_strip_over_limit(),
        ),
    ];
    for (name, bytes) in &headers {
        let (result, peak) = peak_during(|| TiffSource::open(Cursor::new(&bytes[..])));
        assert!(result.is_err(), "{name}: should have been refused");
        assert!(
            peak < MIB,
            "{name}: {peak} bytes were allocated before the file was refused"
        );
    }

    // And the errors are the intended ones, not an accident on the way.
    let open = |bytes: &[u8]| TiffSource::open(Cursor::new(bytes)).map(|_| ());
    assert!(matches!(open(&headers[0].1), Err(IoError::TooLarge(_))));
    assert!(matches!(open(&headers[1].1), Err(IoError::Truncated)));
    assert!(matches!(open(&headers[2].1), Err(IoError::Truncated)));
    assert!(matches!(open(&headers[3].1), Err(IoError::TooLarge(_))));
    match open(&headers[4].1) {
        Err(IoError::TooLarge(why)) => assert!(why.contains("compressed"), "{why}"),
        other => panic!("expected TooLarge, got {other:?}"),
    }

    // A real, good file with a large metadata block does allocate: the
    // limit above is not met by reading nothing at all.
    let page = pe_testkit::PageSpec {
        xmp: Some("x".repeat(2 * MIB)),
        ..pe_testkit::PageSpec::new(8, 8, pe_testkit::Depth::U8, pe_testkit::Chan::Gray)
    };
    let good = pe_testkit::write_tiff(&[page], pe_testkit::Endian::Little);
    let (result, peak) = peak_during(|| TiffSource::open(Cursor::new(&good[..])));
    assert!(result.is_ok());
    assert!(peak >= 2 * MIB - SLACK);
}
