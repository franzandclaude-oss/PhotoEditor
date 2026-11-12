//! A load and the strip gate: a load that needs a large decoded LZW strip
//! while another reader holds the gate waits for it; it does not fail.
//!
//! In its own test binary because the gate is process-wide: no other
//! fixture of this crate has an LZW strip above `LARGE_STRIP_BYTES`.

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, progress, write_file};
use pe_engine::{
    EngineError, Linearizer, LoadHooks, Scan, ScanMemory, SourceFile, load_scan_hooked,
    scan_bytes_needed,
};
use pe_io::{LARGE_STRIP_BYTES, Samples, large_strip_in_use, try_large_strip_permit};
use pe_testkit::{Chan, Comp, Depth, Endian, PageSpec, Strips, pattern, write_tiff};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

const WIDTH: u32 = 2800;
const HEIGHT: u32 = 2600;

/// Long enough for the slowest CI machine; only ever waited out by a failure.
const PATIENCE: Duration = Duration::from_secs(120);

/// Runs a load of `path`, telling `busy` each time it waits for the gate.
/// The second value is whether the gate was still held when the reduced
/// levels were about to be built.
fn load_reporting(
    path: &Path,
    mem: &Arc<ScanMemory>,
    cancel: &AtomicBool,
    busy: &mpsc::Sender<()>,
) -> (Result<Scan, EngineError>, bool) {
    let held_at_reduce = AtomicBool::new(false);
    let on_busy = || {
        let _ = busy.send(());
    };
    let before_reduce = || held_at_reduce.store(large_strip_in_use(), Ordering::SeqCst);
    let hooks = LoadHooks {
        on_busy: Some(&on_busy),
        before_reduce: Some(&before_reduce),
        ..LoadHooks::default()
    };
    let mut src = SourceFile::open(path).unwrap();
    let opened = src.stamp().unwrap();
    let needed = scan_bytes_needed(&src.header().unwrap()).unwrap();
    let grant = mem.reserve(needed).unwrap();
    let got = load_scan_hooked(
        &mut src,
        opened,
        &Linearizer::identity(),
        0,
        grant,
        &progress(cancel),
        &hooks,
    );
    (got, held_at_reduce.load(Ordering::SeqCst))
}

#[test]
fn load_waits_for_the_strip_gate() {
    // One LZW strip of about 21 MB decoded.
    assert!(u64::from(WIDTH) * u64::from(HEIGHT) * 3 > LARGE_STRIP_BYTES);
    let spec = PageSpec {
        comp: Comp::Lzw,
        strips: Strips::Single,
        ..PageSpec::new(WIDTH, HEIGHT, Depth::U8, Chan::Rgb)
    };
    let dir = tempfile::tempdir().unwrap();
    let path = write_file(
        dir.path(),
        "large.tif",
        &write_tiff(&[spec], Endian::Little),
    );
    let mem = ScanMemory::new(256 * MIB);

    // Someone else holds the gate. The load waits; when the gate is given
    // up, it finishes.
    let permit = try_large_strip_permit().unwrap();
    let cancel = AtomicBool::new(false);
    thread::scope(|scope| {
        let (busy_tx, busy_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let (path, mem, cancel) = (&path, &mem, &cancel);
        let loader = scope.spawn(move || {
            let _ = done_tx.send(load_reporting(path, mem, cancel, &busy_tx));
        });
        // It has asked for the strip, been told to wait, and asked again:
        // it is waiting, and it has not given up.
        for _ in 0..3 {
            busy_rx.recv_timeout(PATIENCE).unwrap();
        }
        assert!(!loader.is_finished());
        assert!(done_rx.try_recv().is_err());
        assert!(large_strip_in_use());

        drop(permit);
        let (got, held_at_reduce) = done_rx.recv_timeout(PATIENCE).unwrap();
        let scan = got.unwrap();
        let want: Vec<u8> = (0..HEIGHT)
            .flat_map(|y| {
                (0..WIDTH).flat_map(move |x| (0..3).map(move |c| pattern(x, y, c, Depth::U8) as u8))
            })
            .collect();
        assert!(scan.level0.samples == Samples::U8(want), "wrong pixels");
        assert_eq!(scan.level_count(), 4);
        // The reader, and its strip, went before the pyramid was built.
        assert!(!held_at_reduce);
        assert!(!large_strip_in_use());
    });
    assert_eq!(mem.used(), 0);

    // The gate is never given up, and the load is cancelled while it waits.
    let permit = try_large_strip_permit().unwrap();
    thread::scope(|scope| {
        let (busy_tx, busy_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let (path, mem, cancel) = (&path, &mem, &cancel);
        scope.spawn(move || {
            let _ = done_tx.send(load_reporting(path, mem, cancel, &busy_tx));
        });
        busy_rx.recv_timeout(PATIENCE).unwrap();
        thread::sleep(Duration::from_millis(200));
        assert!(done_rx.try_recv().is_err());
        cancel.store(true, Ordering::SeqCst);
        let (got, _) = done_rx.recv_timeout(PATIENCE).unwrap();
        assert!(
            matches!(got, Err(EngineError::Cancelled)),
            "{:?}",
            got.map(|scan| scan.id)
        );
    });
    assert_eq!(mem.used(), 0);
    // The holder was not disturbed.
    assert!(large_strip_in_use());
    drop(permit);
    assert!(!large_strip_in_use());
}
