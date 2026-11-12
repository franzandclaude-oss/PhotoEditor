//! The strip gate: at most one large decoded LZW strip exists in the
//! process at a time, whatever the number of readers.
//!
//! This lives in its own test binary because the gate is process-wide (every
//! other fixture keeps its LZW strips under `LARGE_STRIP_BYTES`) and because
//! it replaces the global allocator with a counting one. The tests here
//! share the gate, so each holds `GATE_TESTS` while it runs.

#![allow(clippy::unwrap_used)]

mod common;

use pe_io::{
    IoError, LARGE_STRIP_BYTES, Samples, TiffSource, large_strip_in_use, try_large_strip_permit,
};
use pe_testkit::{Chan, Comp, Depth, Endian, PageSpec, Strips, pattern, write_tiff};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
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
            // Counted as the worst case: a move, with the old and the new
            // block both alive while the bytes are copied across.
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

/// The counter is process-wide, and the test harness's own threads allocate
/// and free a little while a test measures. Lower bounds allow for this much.
const SLACK: usize = 64 * 1024;

/// Held by every test that touches the gate or measures memory.
static GATE_TESTS: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    GATE_TESTS.lock().unwrap_or_else(|e| e.into_inner())
}

const WIDTH: u32 = 2800;
const HEIGHT: u32 = 2600;

/// 2800×2600 RGB 8-bit in one LZW strip: about 21 MB decoded, one page.
fn large_strip_file() -> Vec<u8> {
    assert!(u64::from(WIDTH) * u64::from(HEIGHT) * 3 > LARGE_STRIP_BYTES);
    let spec = PageSpec {
        comp: Comp::Lzw,
        strips: Strips::Single,
        ..PageSpec::new(WIDTH, HEIGHT, Depth::U8, Chan::Rgb)
    };
    write_tiff(&[spec], Endian::Little)
}

fn open(bytes: &[u8]) -> TiffSource<Cursor<&[u8]>> {
    TiffSource::open(Cursor::new(bytes)).unwrap()
}

fn assert_row(got: &Samples, y: u32) {
    let want: Vec<u8> = (0..WIDTH)
        .flat_map(|x| (0..3).map(move |c| pattern(x, y, c, Depth::U8) as u8))
        .collect();
    assert_eq!(got, &Samples::U8(want), "row {y}");
}

#[test]
fn one_large_lzw_strip_at_a_time() {
    let _alone = alone();

    // The measurement itself works: a 2 MiB buffer is seen.
    let (buffer, peak) = peak_during(|| vec![1u8; 2 * MIB]);
    // (Other threads of the test harness free a few bytes now and then, and
    // the counter is process-wide: no exact byte counts here.)
    assert!(
        peak >= 2 * MIB - SLACK,
        "the counting allocator saw only {peak}"
    );
    drop(buffer);

    let files = [large_strip_file(), large_strip_file(), large_strip_file()];
    assert_eq!(open(&files[0]).pages().len(), 1, "no thumbnail page");
    let mut one = open(&files[0]);
    let mut two = open(&files[1]);
    let mut three = open(&files[2]);
    assert!(!large_strip_in_use());

    // Reader 1 decodes its strip and holds the permit. The strip really is
    // decoded whole: that is what the gate is for.
    let (got, peak) = peak_during(|| one.read_rows(0, 10, 1));
    assert_row(&got.unwrap(), 10);
    assert!(peak as u64 > LARGE_STRIP_BYTES, "only {peak} bytes at peak");
    // And it peaks at about its own size, not at twice that.
    let strip = (WIDTH * HEIGHT * 3) as usize;
    assert!(
        peak < strip + 17 * MIB,
        "{peak} bytes for a {strip} byte strip"
    );
    assert!(large_strip_in_use());

    // Readers 2 and 3 are told to come back later, having allocated nothing.
    for reader in [&mut two, &mut three] {
        let (got, peak) = peak_during(|| reader.read_rows(0, 10, 1));
        assert!(matches!(got, Err(IoError::Busy)), "{:?}", got.map(|_| ()));
        assert!(peak <= MIB, "a busy reader allocated {peak} bytes");
        // However many rows are asked for: the whole image is 21 MB.
        let (got, peak) = peak_during(|| reader.read_rows(0, 0, HEIGHT));
        assert!(matches!(got, Err(IoError::Busy)), "{:?}", got.map(|_| ()));
        assert!(peak <= MIB, "a busy reader allocated {peak} bytes");
        let mut out = vec![0u8; (WIDTH * 3) as usize];
        let (got, peak) = peak_during(|| reader.read_rows_into_u8(0, 10, 1, &mut out));
        assert!(matches!(got, Err(IoError::Busy)));
        assert!(peak <= MIB, "a busy reader allocated {peak} bytes");
    }
    assert!(large_strip_in_use());

    // Reader 1 goes on reading the strip it holds, without decoding again.
    for y in [11, 0, HEIGHT - 1, 1300] {
        let (got, peak) = peak_during(|| one.read_rows(0, y, 1));
        assert_row(&got.unwrap(), y);
        assert!(
            peak <= MIB,
            "row {y} decoded the strip again ({peak} bytes)"
        );
    }
    assert!(large_strip_in_use());

    // Dropping reader 1 frees the gate for exactly one of the others.
    drop(one);
    assert!(!large_strip_in_use());
    assert_row(&two.read_rows(0, 20, 1).unwrap(), 20);
    assert!(large_strip_in_use());
    assert!(matches!(three.read_rows(0, 20, 1), Err(IoError::Busy)));

    drop(two);
    assert!(!large_strip_in_use());
    assert_row(&three.read_rows(0, 30, 1).unwrap(), 30);
    assert!(large_strip_in_use());
    drop(three);
    assert!(!large_strip_in_use());

    // A reader that fails part-way through a large strip gives the permit
    // back at once, while it is still alive.
    let mut damaged = files[0].clone();
    let middle = damaged.len() / 2;
    damaged[middle..middle + 64].fill(0xff);
    let mut bad = open(&damaged);
    let got = bad.read_rows(0, 10, 1);
    assert!(
        matches!(got, Err(IoError::Read(_) | IoError::Truncated)),
        "{:?}",
        got.map(|_| ())
    );
    assert!(!large_strip_in_use());
    // Nothing was left behind: another reader gets the permit.
    let mut good = open(&files[1]);
    assert_row(&good.read_rows(0, 40, 1).unwrap(), 40);
    assert!(large_strip_in_use());
    assert!(bad.read_rows(0, 10, 1).is_err());
    drop(good);
    drop(bad);
    assert!(!large_strip_in_use());

    // The permit by itself: one at a time, released on drop.
    let permit = try_large_strip_permit().unwrap();
    assert!(large_strip_in_use());
    assert!(try_large_strip_permit().is_none());
    drop(permit);
    assert!(!large_strip_in_use());
}

#[test]
fn small_strips_need_no_permit() {
    let _alone = alone();

    let large = large_strip_file();
    let mut holder = open(&large);
    assert_row(&holder.read_rows(0, 0, 1).unwrap(), 0);
    assert!(large_strip_in_use());

    // A second reader on a file of one LZW strip per row reads everything.
    for comp in [Comp::Lzw, Comp::LzwPredictor2] {
        let spec = PageSpec {
            comp,
            strips: Strips::PerRow,
            ..PageSpec::new(37, 29, Depth::U16, Chan::Rgb)
        };
        let file = write_tiff(&[spec], Endian::Little);
        let mut src = open(&file);
        let got = src.read_rows(0, 0, 29).unwrap();
        let want: Vec<u16> = (0..29)
            .flat_map(|y| {
                (0..37).flat_map(move |x| (0..3).map(move |c| pattern(x, y, c, Depth::U16)))
            })
            .collect();
        assert_eq!(got, Samples::U16(want));
    }
    // The holder was not disturbed.
    assert!(large_strip_in_use());
    assert_row(&holder.read_rows(0, 5, 1).unwrap(), 5);

    // A reader whose cached strip is replaced by a small one lets go of the
    // permit, without being dropped.
    let big_then_small = {
        let big = PageSpec {
            comp: Comp::Lzw,
            strips: Strips::Single,
            ..PageSpec::new(WIDTH, HEIGHT, Depth::U8, Chan::Rgb)
        };
        let small = PageSpec {
            comp: Comp::Lzw,
            strips: Strips::Single,
            ..PageSpec::new(40, 30, Depth::U8, Chan::Rgb)
        };
        write_tiff(&[big, small], Endian::Little)
    };
    drop(holder);
    assert!(!large_strip_in_use());
    let mut src = open(&big_then_small);
    assert_row(&src.read_rows(0, 7, 1).unwrap(), 7);
    assert!(large_strip_in_use());
    src.read_rows(1, 0, 30).unwrap();
    assert!(!large_strip_in_use());
    drop(src);
    assert!(!large_strip_in_use());
}

#[test]
fn large_lzw_strip_peaks_at_its_own_size() {
    let _alone = alone();

    // 4000×3400 RGB 8-bit in one LZW strip: 40.8 MB decoded. A buffer that
    // doubled all the way up would hold 32 MiB and 40.8 MB at once.
    let (width, height) = (4000u32, 3400u32);
    let strip = (width * height * 3) as usize;
    let spec = PageSpec {
        comp: Comp::Lzw,
        strips: Strips::Single,
        ..PageSpec::new(width, height, Depth::U8, Chan::Rgb)
    };
    let file = write_tiff(&[spec], Endian::Little);
    let mut src = open(&file);
    let (got, peak) = peak_during(|| src.read_rows(0, height - 1, 1));
    let want: Vec<u8> = (0..width)
        .flat_map(|x| (0..3).map(move |c| pattern(x, height - 1, c, Depth::U8) as u8))
        .collect();
    assert_eq!(got.unwrap(), Samples::U8(want));
    assert!(peak >= strip - SLACK, "only {peak} bytes at peak");
    assert!(
        peak < strip + 17 * MIB,
        "{peak} bytes for a {strip} byte strip"
    );
    drop(src);
    assert!(!large_strip_in_use());
}

/// Small deterministic noise; no two test runs differ.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

#[test]
fn junk_in_a_large_lzw_strip_fails_cheaply() {
    let _alone = alone();

    // 12,000 × 11,200 RGB in one strip is 403 MB decoded, and 300 kB of
    // compressed data could just hold it, so `open` has no objection. But
    // these 300 kB are not such data.
    let payloads = [
        ("noise", noise(300_000)),
        ("0x55", vec![0x55; 300_000]),
        ("zeros", vec![0; 300_000]),
    ];
    for (name, payload) in &payloads {
        let file = common::lzw_rgb8_page(12_000, 11_200, payload);
        let mut src = open(&file);
        for rows in [1, 4] {
            let (got, peak) = peak_during(|| src.read_rows(0, 0, rows));
            assert!(
                matches!(got, Err(IoError::Read(_) | IoError::Truncated)),
                "{name}: {:?}",
                got.map(|_| ())
            );
            assert!(peak <= 2 * MIB, "{name}: {peak} bytes for a strip of junk");
            // The strip is a large one: its permit went back with the failure.
            assert!(!large_strip_in_use(), "{name}");
        }
    }
}

/// A reader that notes whether the gate was taken at any of its reads.
struct Watched<'a> {
    inner: Cursor<&'a [u8]>,
    watching: Rc<Cell<bool>>,
    held_at_a_read: Rc<Cell<bool>>,
}

impl Read for Watched<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.watching.get() && large_strip_in_use() {
            self.held_at_a_read.set(true);
        }
        self.inner.read(buf)
    }
}

impl Seek for Watched<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

#[test]
fn permit_is_given_back_before_a_small_strip_is_decoded() {
    let _alone = alone();

    let big = PageSpec {
        comp: Comp::Lzw,
        strips: Strips::Single,
        ..PageSpec::new(WIDTH, HEIGHT, Depth::U8, Chan::Rgb)
    };
    let small = PageSpec {
        comp: Comp::Lzw,
        strips: Strips::Single,
        ..PageSpec::new(40, 30, Depth::U8, Chan::Rgb)
    };
    let file = write_tiff(&[big, small], Endian::Little);
    let watching = Rc::new(Cell::new(false));
    let held_at_a_read = Rc::new(Cell::new(false));
    let mut src = TiffSource::open(Watched {
        inner: Cursor::new(&file[..]),
        watching: Rc::clone(&watching),
        held_at_a_read: Rc::clone(&held_at_a_read),
    })
    .unwrap();

    assert_row(&src.read_rows(0, 7, 1).unwrap(), 7);
    assert!(large_strip_in_use());
    watching.set(true);
    src.read_rows(1, 0, 30).unwrap();
    assert!(
        !held_at_a_read.get(),
        "the small strip was read from the file with the permit still held"
    );
    assert!(!large_strip_in_use());
}
