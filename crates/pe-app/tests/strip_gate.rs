//! Thumbnails and the strip gate (plan, Task 15; R3-M1): a thumbnail that
//! needs a large decoded strip while another reader holds the gate is
//! "busy", tried again later, never "unreadable" and never cached.
//!
//! In its own test binary because the gate is process-wide.

#![allow(clippy::unwrap_used)]

use pe_app::dirs::AppDirs;
use pe_app::photo_state::{DiskStore, EditsStore};
use pe_app::strip::thumbs::{Thumb, make_thumb};
use pe_app::worker::Worker;
use pe_engine::{ScanMemory, TileCache};
use pe_io::{LARGE_STRIP_BYTES, large_strip_in_use, try_large_strip_permit};
use pe_testkit::{Chan, Comp, Depth, Endian, PageSpec, Strips, write_tiff};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;

/// The gate is process-wide, so the tests here take turns.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
const WIDTH: u32 = 2800;
const HEIGHT: u32 = 2600;

/// A scan whose only strip is LZW and larger than the gate's limit, with
/// no thumbnail page and no edits file.
fn large_scan(dir: &Path, name: &str) -> PathBuf {
    assert!(u64::from(WIDTH) * u64::from(HEIGHT) * 3 > LARGE_STRIP_BYTES);
    let spec = PageSpec {
        comp: Comp::Lzw,
        strips: Strips::Single,
        ..PageSpec::new(WIDTH, HEIGHT, Depth::U8, Chan::Rgb)
    };
    let path = dir.join(name);
    fs::write(&path, write_tiff(&[spec], Endian::Little)).unwrap();
    path
}

fn worker(home: &Path) -> Worker {
    let dirs = AppDirs {
        config: home.join("config"),
        cache: home.join("cache"),
        data: home.join("data"),
        documents: home.join("documents"),
    };
    Worker::new(
        Arc::new(TileCache::new(64 * MIB)),
        ScanMemory::new(256 * MIB),
        Arc::new(DiskStore) as Arc<dyn EditsStore>,
        dirs,
        || {},
    )
}

fn cached_thumbs(cache: &Path) -> usize {
    fs::read_dir(cache.join("thumbs2")).map_or(0, |entries| entries.count())
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn busy_thumbnail_is_retried_not_failed() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let scans = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let (a, b) = (
        large_scan(scans.path(), "a.tif"),
        large_scan(scans.path(), "b.tif"),
    );
    let cache = home.path().join("cache");

    // Someone else holds the gate: both are busy, neither is unreadable,
    // and nothing is cached.
    let permit = try_large_strip_permit().unwrap();
    assert_eq!(make_thumb(&a, &cache), Thumb::Busy);
    assert_eq!(make_thumb(&b, &cache), Thumb::Busy);
    assert_eq!(cached_thumbs(&cache), 0);

    // The same through the worker: waiting, not failed.
    let w = worker(home.path());
    let both = [a.clone(), b.clone()];
    w.want_thumbs(&both);
    until("both to find the gate held", || w.thumbs_waiting());
    assert!(w.take_thumbs().is_empty());
    assert_eq!(cached_thumbs(&cache), 0);

    // The gate is given up. The strip asks again as it does while
    // something is waiting, and both are made, one large strip at a time
    // (the gate itself admits only one).
    drop(permit);
    let mut made = Vec::new();
    until("both thumbnails", || {
        made.extend(w.take_thumbs());
        // As the strip does: only those it has no thumbnail for yet.
        let missing: Vec<PathBuf> = both
            .iter()
            .filter(|p| !made.iter().any(|(m, _)| m == *p))
            .cloned()
            .collect();
        w.want_thumbs(&missing);
        missing.is_empty()
    });
    assert!(made.iter().all(|(_, t)| matches!(t, Thumb::Ready { .. })));
    assert!(!w.thumbs_waiting());
    assert_eq!(cached_thumbs(&cache), 2);
    assert!(!large_strip_in_use());
}

#[test]
fn a_busy_thumbnail_no_longer_wanted_is_dropped() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let scans = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let a = large_scan(scans.path(), "a.tif");
    let w = worker(home.path());

    let permit = try_large_strip_permit().unwrap();
    w.want_thumbs(std::slice::from_ref(&a));
    until("it to find the gate held", || w.thumbs_waiting());
    // The strip scrolled away.
    w.want_thumbs(&[]);
    assert!(!w.thumbs_waiting());
    drop(permit);
    thread::sleep(Duration::from_millis(400));
    w.want_thumbs(&[]);
    thread::sleep(Duration::from_millis(100));
    assert!(w.take_thumbs().is_empty());
    assert_eq!(cached_thumbs(&home.path().join("cache")), 0);
    assert!(!large_strip_in_use());
}
