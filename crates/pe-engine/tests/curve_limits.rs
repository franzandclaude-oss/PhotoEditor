//! A curve's points are refused at the limit while they are read (R-C3,
//! R-C4), not built in full first. Its own test binary, because it watches
//! every allocation in the process: run beside another test, it would count
//! that test's allocations too.

#![allow(clippy::unwrap_used)]

use pe_engine::{Curve, MAX_CURVE_POINTS};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Watching;
static WATCH: AtomicBool = AtomicBool::new(false);
static LARGEST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is passed straight to the system allocator; the
// watching is only bookkeeping.
unsafe impl GlobalAlloc for Watching {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.load(Ordering::Relaxed) {
            LARGEST.fetch_max(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if WATCH.load(Ordering::Relaxed) {
            LARGEST.fetch_max(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if WATCH.load(Ordering::Relaxed) {
            LARGEST.fetch_max(size, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Watching = Watching;

/// A curve of `count` points, as JSON.
fn curve_json(count: usize) -> String {
    let mut json = String::from("{\"points\":[");
    for i in 0..count {
        if i > 0 {
            json.push(',');
        }
        json.push_str("[0.5,0.5]");
    }
    json.push_str("]}");
    json
}

/// The largest single allocation while `json` is read as a curve, and
/// whether it was read.
fn largest_while_reading(json: &str) -> (usize, bool) {
    LARGEST.store(0, Ordering::SeqCst);
    WATCH.store(true, Ordering::SeqCst);
    let result = serde_json::from_str::<Curve>(json);
    let read = result.is_ok();
    drop(result);
    WATCH.store(false, Ordering::SeqCst);
    (LARGEST.load(Ordering::SeqCst), read)
}

#[test]
fn long_curves_are_refused_while_read() {
    // The strings are built before anything is watched.
    let longest = curve_json(MAX_CURVE_POINTS);
    let hostile = [curve_json(100_000), curve_json(2_000_000)];

    // The most a curve may have is read (it is checked for spacing later).
    let (largest, read) = largest_while_reading(&longest);
    assert!(read, "{MAX_CURVE_POINTS} points");
    assert!(largest < 4096, "{largest}");

    for json in &hostile {
        let (largest, read) = largest_while_reading(json);
        eprintln!(
            "curve JSON {} bytes; largest allocation {largest}",
            json.len()
        );
        assert!(!read, "{} bytes of points were read", json.len());
        assert!(
            largest < 4096,
            "the points were built before they were refused ({largest} bytes at once)"
        );
    }
}
