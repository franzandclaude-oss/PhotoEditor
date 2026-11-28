//! IH-14: an `edit.json` that is one long list is refused at the list's
//! limit, not built in full first. Its own test binary, because it watches
//! every allocation in the process: run beside another test, it would count
//! that test's allocations too.

#![allow(clippy::unwrap_used)]
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use zip::{ZipWriter, write::SimpleFileOptions};

struct Watching;
static WATCH: AtomicBool = AtomicBool::new(false);
static LARGEST: AtomicUsize = AtomicUsize::new(0);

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

/// A container whose `edit.json` is `json`.
fn container_with(json: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("edit.json", options).unwrap();
    zip.write_all(json).unwrap();
    zip.finish().unwrap().into_inner()
}

/// The largest single allocation while `bytes` is loaded, and the result.
fn largest_while_loading(bytes: &[u8]) -> (usize, bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hostile.pedit");
    std::fs::write(&path, bytes).unwrap();
    LARGEST.store(0, Ordering::SeqCst);
    WATCH.store(true, Ordering::SeqCst);
    let result = pe_sidecar::load_main_only(&path);
    WATCH.store(false, Ordering::SeqCst);
    (LARGEST.load(Ordering::SeqCst), result.is_ok())
}

#[test]
fn long_lists_in_edit_json_are_refused_while_they_are_read() {
    // IH-14: about 8 MiB of `edit.json` that is one list of millions of
    // tiny items. Reading the JSON itself takes at most twice its size; the
    // list must be refused at its limit, not built in full first.
    // A version whose edits are all defaults is 20 bytes of JSON.
    // Format 2 (read through `migrate`) and format 3 (the current format)
    // are both read through the same bounded lists.
    for format in [2, 3] {
        for (field, item, items) in [
            ("profiles", "\"\"", 2_500_000),
            ("supersedes", "\"\"", 2_500_000),
            ("versions", "{\"name\":\"\",\"doc\":{}}", 400_000),
        ] {
            // The format number first, so the whole file is read as that format.
            let mut json = format!("{{\"format_version\":{format},\"{field}\":[");
            for i in 0..items {
                if i > 0 {
                    json.push(',');
                }
                json.push_str(item);
            }
            json.push_str("]}");
            let (largest, loaded) = largest_while_loading(&container_with(json.as_bytes()));
            eprintln!(
                "format {format}, {field}: edit.json {} bytes; largest allocation {largest}",
                json.len()
            );
            assert!(!loaded, "format {format}, {field}");
            assert!(
                largest <= 2 * json.len() + (1 << 20),
                "format {format}, {field}: the list was built before it was refused ({largest} bytes at once)"
            );
        }
    }
}
