//! Reading pixels: every sample layout the reader accepts, and files that
//! are cut short or damaged.

#![allow(clippy::unwrap_used)]

mod common;

use common::{long, short};
use pe_io::{IoError, PageRole, SampleDepth, Samples, TiffSource};
use pe_testkit::{Chan, Comp, Depth, Endian, PageSpec, Strips, hdri_raw, pattern, write_tiff};
use std::cell::Cell;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::rc::Rc;

fn open(bytes: &[u8]) -> Result<TiffSource<Cursor<&[u8]>>, IoError> {
    TiffSource::open(Cursor::new(bytes))
}

fn channels(chan: Chan) -> u32 {
    match chan {
        Chan::Gray => 1,
        Chan::Rgb => 3,
    }
}

/// Asserts that `got` holds rows `y0..` of a page of the given shape and
/// that every sample follows the fixture pattern.
fn assert_pattern(got: &Samples, width: u32, y0: u32, rows: u32, depth: Depth, chan: Chan) {
    let chans = channels(chan);
    let want: Vec<u16> = (y0..y0 + rows)
        .flat_map(|y| {
            (0..width).flat_map(move |x| (0..chans).map(move |c| pattern(x, y, c, depth)))
        })
        .collect();
    assert_eq!(got.len(), want.len(), "sample count of rows {y0}+{rows}");
    match (got, depth) {
        (Samples::U8(got), Depth::U8) => {
            let got: Vec<u16> = got.iter().map(|&v| u16::from(v)).collect();
            assert_eq!(got, want, "rows {y0}+{rows}");
        }
        (Samples::U16(got), Depth::U16) => assert_eq!(got, &want, "rows {y0}+{rows}"),
        _ => panic!("samples of the wrong depth for rows {y0}+{rows}"),
    }
}

/// Writes a 37×29 fixture, reads it in three uneven row bands and asserts
/// every sample equals `pattern(x, y, c)`.
fn check(spec: &PageSpec, endian: Endian) {
    let file = write_tiff(std::slice::from_ref(spec), endian);
    let mut src = open(&file).unwrap();
    let case = format!("{spec:?} {endian:?}");
    assert!(src.page_is_readable(0), "{case}");

    // Uneven bands, deliberately not in file order.
    for (y0, rows) in [(18, 11), (0, 5), (5, 13)] {
        let got = src
            .read_rows(0, y0, rows)
            .unwrap_or_else(|err| panic!("{case}: rows {y0}+{rows}: {err}"));
        assert_pattern(&got, spec.width, y0, rows, spec.depth, spec.chan);
    }

    // The same through the caller-owned form, whole page at once.
    let n = (spec.width * spec.height * channels(spec.chan)) as usize;
    let whole = match spec.depth {
        Depth::U8 => {
            let mut out = vec![0xaau8; n];
            src.read_rows_into_u8(0, 0, spec.height, &mut out).unwrap();
            assert!(src.read_rows_into_u16(0, 0, 1, &mut [0; 4]).is_err());
            Samples::U8(out)
        }
        Depth::U16 => {
            let mut out = vec![0xaaaau16; n];
            src.read_rows_into_u16(0, 0, spec.height, &mut out).unwrap();
            assert!(src.read_rows_into_u8(0, 0, 1, &mut [0; 4]).is_err());
            Samples::U16(out)
        }
    };
    assert_pattern(&whole, spec.width, 0, spec.height, spec.depth, spec.chan);
}

#[test]
fn matrix_roundtrips() {
    let mut cases = 0;
    for depth in [Depth::U8, Depth::U16] {
        for chan in [Chan::Gray, Chan::Rgb] {
            for comp in [Comp::None, Comp::Lzw, Comp::LzwPredictor2] {
                for strips in [Strips::PerRow, Strips::Single, Strips::Rows(8)] {
                    for endian in [Endian::Little, Endian::Big] {
                        let spec = PageSpec {
                            strips,
                            comp,
                            ..PageSpec::new(37, 29, depth, chan)
                        };
                        check(&spec, endian);
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 72);
}

/// Counts the bytes actually handed out by the reader underneath.
struct CountingReader<R> {
    inner: R,
    read: Rc<Cell<u64>>,
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read.set(self.read.get() + n as u64);
        Ok(n)
    }
}

impl<R: Seek> Seek for CountingReader<R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

#[test]
fn single_strip_uncompressed_reads_only_requested_bytes() {
    let spec = PageSpec::new(4000, 3000, Depth::U8, Chan::Rgb);
    let file = write_tiff(&[spec], Endian::Little);
    assert!(file.len() >= 36_000_000);

    // Through a `BufReader`, as real callers pass, so its read-ahead is
    // inside the allowance too.
    let read = Rc::new(Cell::new(0));
    let reader = io::BufReader::new(CountingReader {
        inner: Cursor::new(&file[..]),
        read: Rc::clone(&read),
    });
    let mut src = TiffSource::open(reader).unwrap();
    let after_open = read.get();

    let got = src.read_rows(0, 1500, 2).unwrap();
    assert_pattern(&got, 4000, 1500, 2, Depth::U8, Chan::Rgb);
    let used = read.get() - after_open;
    assert!(
        used <= 2 * 4000 * 3 + 65536,
        "{used} bytes were read for two rows"
    );
}

#[test]
fn ir_page_reads() {
    let file = hdri_raw(64, 48);
    let mut src = open(&file).unwrap();
    assert_eq!(src.ir_page().unwrap().index, 2);
    assert_eq!(src.pages()[2].role, PageRole::Infrared);
    let got = src.read_rows(2, 0, 48).unwrap();
    assert!(matches!(got, Samples::U16(_)));
    assert_pattern(&got, 64, 0, 48, Depth::U16, Chan::Gray);

    // The other two pages read as well, in any order.
    let got = src.read_rows(0, 40, 8).unwrap();
    assert_pattern(&got, 64, 40, 8, Depth::U16, Chan::Rgb);
    let got = src.read_rows(1, 0, 16).unwrap();
    assert_pattern(&got, 21, 0, 16, Depth::U16, Chan::Rgb);
}

#[test]
fn rows_out_of_range_is_error() {
    for comp in [Comp::None, Comp::Lzw] {
        let spec = PageSpec {
            comp,
            ..PageSpec::new(37, 29, Depth::U8, Chan::Rgb)
        };
        let file = write_tiff(&[spec], Endian::Little);
        let mut src = open(&file).unwrap();
        assert!(matches!(src.read_rows(0, 29, 1), Err(IoError::Read(_))));
        assert!(matches!(src.read_rows(0, 28, 2), Err(IoError::Read(_))));
        assert!(matches!(
            src.read_rows(0, u32::MAX, u32::MAX),
            Err(IoError::Read(_))
        ));
        // A page the file does not have.
        assert!(matches!(src.read_rows(1, 0, 1), Err(IoError::Read(_))));
        assert!(matches!(
            src.read_rows(usize::MAX, 0, 1),
            Err(IoError::Read(_))
        ));
        let mut one_row = [0u8; 37 * 3];
        assert!(matches!(
            src.read_rows_into_u8(usize::MAX, 0, 1, &mut one_row),
            Err(IoError::Read(_))
        ));
        // A slice of the wrong length is refused, not half filled.
        let mut short_out = [0u8; 37 * 3 - 1];
        assert!(matches!(
            src.read_rows_into_u8(0, 0, 1, &mut short_out),
            Err(IoError::Read(_))
        ));
        // The last row is still there.
        let got = src.read_rows(0, 28, 1).unwrap();
        assert_pattern(&got, 37, 28, 1, Depth::U8, Chan::Rgb);
    }
}

#[test]
fn truncated_file_is_an_error_not_a_panic() {
    for comp in [Comp::None, Comp::Lzw] {
        let spec = PageSpec {
            comp,
            strips: Strips::Rows(8),
            ..PageSpec::new(37, 29, Depth::U16, Chan::Rgb)
        };
        let file = write_tiff(&[spec], Endian::Little);

        let cut = &file[..file.len() * 6 / 10];
        assert!(
            matches!(open(cut), Err(IoError::Truncated)),
            "{comp:?}: {:?}",
            open(cut).map(|_| ())
        );

        assert!(open(&file[..6]).is_err(), "{comp:?}: six bytes");
    }
}

/// Small deterministic noise; no two test runs differ.
fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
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
fn damaged_strip_is_an_error_not_a_panic() {
    let (width, height) = (200u32, 150u32);
    let row_samples = (width * 3) as usize;
    let mut failures = 0;
    for strips in [Strips::Single, Strips::Rows(8)] {
        for comp in [Comp::Lzw, Comp::LzwPredictor2] {
            let spec = PageSpec {
                comp,
                strips,
                ..PageSpec::new(width, height, Depth::U16, Chan::Rgb)
            };
            let good = write_tiff(&[spec], Endian::Little);
            for seed in 1..=24u64 {
                // The headers are a few hundred bytes at the front; the
                // middle of the file is the middle of the pixel data.
                let mut file = good.clone();
                let (from, len) = (file.len() / 2, 40.min(file.len() / 8));
                file[from..from + len].copy_from_slice(&noise(seed, len));

                // The file is as long as before: `open` has no objection.
                let mut src = open(&file).unwrap();

                // Whatever happens, it is an error or exactly the samples
                // asked for, never more and never a panic.
                match src.read_rows(0, 0, height) {
                    Ok(got) => assert_eq!(got.len(), row_samples * height as usize),
                    Err(_) => failures += 1,
                }
                for y in (0..height).step_by(7) {
                    let mut out = vec![0u16; row_samples];
                    let _ = src.read_rows_into_u16(0, y, 1, &mut out);
                    if let Ok(got) = src.read_rows(0, y, 1) {
                        assert_eq!(got.len(), row_samples);
                    }
                }

                // With several strips, the ones before the damage are whole.
                if strips == Strips::Rows(8) {
                    let got = src.read_rows(0, 0, 8).unwrap();
                    assert_pattern(&got, width, 0, 8, Depth::U16, Chan::Rgb);
                }
            }
        }
    }
    // The damage is real: at least some of it is noticed.
    assert!(failures > 0);
}

#[test]
fn strip_ending_early_is_an_error() {
    // An LZW strip that is valid but decodes to fewer rows than the page
    // claims: the data of a 37×20 page under the header of a 37×29 one.
    let spec = |height| PageSpec {
        comp: Comp::Lzw,
        ..PageSpec::new(37, height, Depth::U8, Chan::Gray)
    };
    let mut file = write_tiff(&[spec(20)], Endian::Little);
    let at = file
        .windows(12)
        .position(|w| w == [1, 1, 4, 0, 1, 0, 0, 0, 20, 0, 0, 0])
        .unwrap();
    file[at + 8] = 29; // ImageLength
    let rows = file
        .windows(12)
        .position(|w| w == [22, 1, 4, 0, 1, 0, 0, 0, 20, 0, 0, 0])
        .unwrap();
    file[rows + 8] = 29; // RowsPerStrip
    let mut src = open(&file).unwrap();
    assert!(matches!(src.read_rows(0, 0, 29), Err(IoError::Truncated)));
    assert!(matches!(src.read_rows(0, 3, 1), Err(IoError::Truncated)));
}

#[test]
fn golden_from_other_software() {
    let file = include_bytes!("data/golden_lzw_pred2_u16.tif");
    let mut src = open(file).unwrap();
    let page = src.image_page().clone();
    assert_eq!((page.width, page.height), (16, 8));
    assert_eq!(page.depth, SampleDepth::U16);
    assert_eq!(
        page.compression,
        pe_io::Compression::Lzw { predictor2: true }
    );
    let got = src.read_rows(0, 0, 8).unwrap();
    assert_pattern(&got, 16, 0, 8, Depth::U16, Chan::Rgb);
    // And row by row, backwards.
    for y in (0..8).rev() {
        let got = src.read_rows(0, y, 1).unwrap();
        assert_pattern(&got, 16, y, 1, Depth::U16, Chan::Rgb);
    }
}

/// Makes the Predictor entry (one SHORT of value 2) claim two values.
fn spoil_predictor(file: &mut [u8]) {
    let at = file
        .windows(12)
        .position(|w| w == [0x3d, 1, 3, 0, 1, 0, 0, 0, 2, 0, 0, 0])
        .unwrap();
    file[at + 4] = 2;
}

#[test]
fn malformed_predictor_is_refused_not_ignored() {
    // Read as "no predictor", these rows would come back as differences.
    let spec = PageSpec {
        comp: Comp::LzwPredictor2,
        ..PageSpec::new(37, 29, Depth::U16, Chan::Rgb)
    };
    let mut file = write_tiff(std::slice::from_ref(&spec), Endian::Little);
    spoil_predictor(&mut file);
    match open(&file) {
        Err(IoError::Unsupported { found }) => {
            assert!(found.contains("predictor"), "{found}");
        }
        other => panic!("expected Unsupported, got {:?}", other.map(|_| ())),
    }

    // On a second page it makes a thumbnail that is listed but not read.
    let image = PageSpec::new(64, 48, Depth::U8, Chan::Rgb);
    let mut file = write_tiff(&[image, spec], Endian::Little);
    spoil_predictor(&mut file);
    let mut src = open(&file).unwrap();
    assert_eq!(src.pages()[1].role, PageRole::Thumbnail);
    assert!(!src.page_is_readable(1));
    assert!(matches!(src.read_rows(1, 0, 1), Err(IoError::Read(_))));
    let got = src.read_rows(0, 0, 48).unwrap();
    assert_pattern(&got, 64, 0, 48, Depth::U8, Chan::Rgb);
}

#[test]
fn zero_byte_file_is_error() {
    assert!(open(&[]).is_err());
}

#[test]
fn unreadable_page_is_an_error_not_a_panic() {
    // A JPEG-compressed second page: listed, never decoded.
    let mut file = write_tiff(
        &[PageSpec::new(40, 30, Depth::U8, Chan::Rgb)],
        Endian::Little,
    );
    common::append_page(
        &mut file,
        |tail| {
            vec![
                long(256, 20),
                long(257, 15),
                short(258, 8),
                short(259, 7), // JPEG
                short(262, 1),
                long(273, tail),
                short(277, 1),
                long(278, 15),
                long(279, 24),
            ]
        },
        &[0xff; 24],
    );
    let mut src = open(&file).unwrap();
    assert!(src.page_is_readable(0));
    assert!(!src.page_is_readable(1));
    assert!(!src.page_is_readable(2));
    assert!(matches!(src.read_rows(1, 0, 1), Err(IoError::Read(_))));
    let mut out = [0u8; 20];
    assert!(matches!(
        src.read_rows_into_u8(1, 0, 1, &mut out),
        Err(IoError::Read(_))
    ));
    // The image page is unaffected.
    let got = src.read_rows(0, 0, 30).unwrap();
    assert_pattern(&got, 40, 0, 30, Depth::U8, Chan::Rgb);
}

#[test]
fn samples_with_len() {
    let a = Samples::with_len(SampleDepth::U8, 5);
    assert_eq!(a, Samples::U8(vec![0; 5]));
    assert_eq!(a.len(), 5);
    let b = Samples::with_len(SampleDepth::U16, 7);
    assert_eq!(b, Samples::U16(vec![0; 7]));
    assert_eq!(b.len(), 7);
    assert!(Samples::with_len(SampleDepth::U16, 0).is_empty());
}

#[test]
fn noisy_lzw_strips_decode_to_the_last_byte() {
    // Real scans are noise to a compressor: the code table fills and is
    // reset many times, and the last code of a strip can still be inside
    // the decoder when the strip's bytes have all been handed over. The
    // pattern fixtures compress too well to show that.
    for (width, seed) in [
        (1u32, 1u64),
        (7, 2),
        (100, 3),
        (2685, 4),
        (2685, 5),
        (4637, 6),
    ] {
        for height in [1u32, 3, 4] {
            let pixels = noise(seed + u64::from(height) * 100, (width * height) as usize);
            let strip = weezl::encode::Encoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
                .encode(&pixels)
                .unwrap();
            let entries = [
                long(256, width),
                long(257, height),
                short(258, 8),
                short(259, 5), // LZW
                short(262, 1),
                long(273, common::tail_at(9)),
                short(277, 1),
                long(278, height),
                long(279, strip.len() as u32),
            ];
            let file = common::one_page(&entries, &strip);
            let mut src = open(&file).unwrap();
            let got = src
                .read_rows(0, 0, height)
                .unwrap_or_else(|err| panic!("{width}×{height}: {err}"));
            assert_eq!(got, Samples::U8(pixels), "{width}×{height}");
        }
    }
}
