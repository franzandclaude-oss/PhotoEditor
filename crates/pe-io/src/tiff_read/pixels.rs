//! Reading pixels from a file whose structure `open` has validated.
//!
//! Uncompressed strips are never held whole: the reader seeks to the rows
//! that were asked for and reads only those. LZW strips are decoded whole,
//! one at a time, and the most recent one is kept so that reading rows in
//! sequence does not decode it again. A decoded strip above
//! [`LARGE_STRIP_BYTES`] may exist only once in the whole process; the strip
//! gate below sees to that.

use super::TiffSource;
use super::ifd::no_memory;
use super::pages::{Compression, SampleDepth};
use crate::IoError;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use weezl::decode::Configuration;
use weezl::{BitOrder, LzwStatus};

/// Decoded size above which an LZW strip needs the process-wide permit.
pub const LARGE_STRIP_BYTES: u64 = 16 * 1024 * 1024;

/// File bytes are moved through a buffer of this size.
const CHUNK: usize = 64 * 1024;

/// A decoded strip's buffer starts at this size (or the strip's, if that is
/// smaller) and doubles as the decoder fills it, up to `GROW_ONCE_BYTES`.
const FIRST_DECODED_BYTES: usize = 256 * 1024;

/// Once a strip has really yielded this much, its buffer is taken to the
/// strip's full size in one step. So a genuine large strip peaks at its own
/// size plus at most this (the old buffer, while it is moved), and junk that
/// never yields this much never costs more than about twice this.
const GROW_ONCE_BYTES: usize = 16 * 1024 * 1024;

static LARGE_STRIP_HELD: AtomicBool = AtomicBool::new(false);

/// The right to hold one large decoded LZW strip. Process-wide: held by at
/// most one reader at a time, and given back when dropped.
#[derive(Debug)]
pub struct StripPermit {
    _private: (),
}

impl Drop for StripPermit {
    fn drop(&mut self) {
        LARGE_STRIP_HELD.store(false, Ordering::SeqCst);
    }
}

/// Takes the permit if nobody holds it. Never waits.
pub fn try_large_strip_permit() -> Option<StripPermit> {
    LARGE_STRIP_HELD
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .ok()
        .map(|_| StripPermit { _private: () })
}

/// Whether some reader holds a large decoded strip right now.
pub fn large_strip_in_use() -> bool {
    LARGE_STRIP_HELD.load(Ordering::SeqCst)
}

/// Pixel samples, interleaved, native-endian in memory.
#[derive(Debug, Clone, PartialEq)]
pub enum Samples {
    U8(Vec<u8>),
    U16(Vec<u16>),
}

impl Samples {
    /// Number of samples (not bytes).
    pub fn len(&self) -> usize {
        match self {
            Samples::U8(v) => v.len(),
            Samples::U16(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `n` zero samples of the given depth.
    pub fn with_len(depth: SampleDepth, n: usize) -> Self {
        match depth {
            SampleDepth::U8 => Samples::U8(vec![0; n]),
            SampleDepth::U16 => Samples::U16(vec![0; n]),
        }
    }

    /// As `with_len`, but a refusal by the system is an error.
    fn try_with_len(depth: SampleDepth, n: usize) -> Result<Self, IoError> {
        fn zeros<T: Clone + Default>(n: usize) -> Result<Vec<T>, IoError> {
            let mut v = Vec::new();
            v.try_reserve_exact(n).map_err(no_memory)?;
            v.resize(n, T::default());
            Ok(v)
        }
        Ok(match depth {
            SampleDepth::U8 => Samples::U8(zeros(n)?),
            SampleDepth::U16 => Samples::U16(zeros(n)?),
        })
    }
}

/// A decoded LZW strip: samples in native byte order, predictor undone.
///
/// The fields are dropped in this order, so the buffer is freed before the
/// permit is given back.
#[derive(Debug)]
pub(super) struct CachedStrip {
    page: usize,
    strip: usize,
    data: Vec<u8>,
    /// Held for as long as `data` is a large strip.
    permit: Option<StripPermit>,
}

/// Where the samples go.
enum Out<'a> {
    U8(&'a mut [u8]),
    U16(&'a mut [u16]),
}

impl Out<'_> {
    fn len(&self) -> usize {
        match self {
            Out::U8(v) => v.len(),
            Out::U16(v) => v.len(),
        }
    }

    fn depth(&self) -> SampleDepth {
        match self {
            Out::U8(_) => SampleDepth::U8,
            Out::U16(_) => SampleDepth::U16,
        }
    }
}

/// What is needed to find rows in a page. All of it was checked by `open`.
#[derive(Clone, Copy)]
struct Shape {
    height: u32,
    /// Samples per pixel.
    step: usize,
    row_samples: usize,
    row_bytes: usize,
    depth: SampleDepth,
    compression: Compression,
}

fn read_error(text: impl Into<String>) -> IoError {
    IoError::Read(text.into())
}

fn to_usize(n: u64) -> Result<usize, IoError> {
    usize::try_from(n).map_err(|_| IoError::TooLarge("it does not fit in memory".to_string()))
}

impl<R: Read + Seek> TiffSource<R> {
    /// Whether the pixels of `page` can be read. A thumbnail page in a
    /// format the reader does not handle is listed but cannot be read.
    pub fn page_is_readable(&self, page: usize) -> bool {
        self.layouts.get(page).is_some_and(Option::is_some)
    }

    /// Rows `y0..y0+rows` of `page`, interleaved. Rows may be requested in
    /// any order.
    pub fn read_rows(&mut self, page: usize, y0: u32, rows: u32) -> Result<Samples, IoError> {
        let shape = self.shape(page, y0, rows)?;
        let n = (rows as usize)
            .checked_mul(shape.row_samples)
            .ok_or_else(|| read_error("too many rows were asked for"))?;
        // If these rows need the large-strip permit, it is taken before the
        // rows are allocated: a busy reader allocates nothing.
        let mut permit = self.permit_for(page, y0, rows, &shape)?;
        let mut samples = Samples::try_with_len(shape.depth, n)?;
        let out = match &mut samples {
            Samples::U8(v) => Out::U8(v),
            Samples::U16(v) => Out::U16(v),
        };
        self.read_into(page, y0, rows, out, &mut permit)?;
        Ok(samples)
    }

    /// Takes the large-strip permit ahead of a read that is going to need
    /// it and does not have it; `Busy` if another reader holds it. `None`
    /// when the read can do without, or this reader holds the permit now.
    fn permit_for(
        &self,
        page: usize,
        y0: u32,
        rows: u32,
        shape: &Shape,
    ) -> Result<Option<StripPermit>, IoError> {
        if rows == 0 || !matches!(shape.compression, Compression::Lzw { .. }) {
            return Ok(None);
        }
        let Some(rows_per_strip) = self.layouts[page].as_ref().map(|l| l.rows_per_strip) else {
            return Ok(None);
        };
        // The first strip of the read is its largest: only the last strip of
        // a page is shorter than the others.
        let first_row = y0 / rows_per_strip * rows_per_strip;
        let strip_rows = rows_per_strip.min(shape.height - first_row);
        let large = u64::from(strip_rows) * shape.row_bytes as u64 > LARGE_STRIP_BYTES;
        let holds_permit = self.cached.as_ref().is_some_and(|c| c.permit.is_some());
        if large && !holds_permit {
            return Ok(Some(try_large_strip_permit().ok_or(IoError::Busy)?));
        }
        Ok(None)
    }

    /// The same, into a caller-owned slice; the page must be 8-bit and the
    /// slice exactly as long as the rows.
    pub fn read_rows_into_u8(
        &mut self,
        page: usize,
        y0: u32,
        rows: u32,
        out: &mut [u8],
    ) -> Result<(), IoError> {
        self.read_into(page, y0, rows, Out::U8(out), &mut None)
    }

    /// The same, into a caller-owned slice; the page must be 16-bit and the
    /// slice exactly as long as the rows.
    pub fn read_rows_into_u16(
        &mut self,
        page: usize,
        y0: u32,
        rows: u32,
        out: &mut [u16],
    ) -> Result<(), IoError> {
        self.read_into(page, y0, rows, Out::U16(out), &mut None)
    }

    /// Checks the request against the page and describes the page.
    fn shape(&self, page: usize, y0: u32, rows: u32) -> Result<Shape, IoError> {
        let info = self
            .pages
            .get(page)
            .ok_or_else(|| read_error(format!("it has no page {}", page.saturating_add(1))))?;
        if !self.page_is_readable(page) {
            return Err(read_error(format!(
                "page {} is in a format that cannot be read",
                page.saturating_add(1)
            )));
        }
        if y0.checked_add(rows).is_none_or(|end| end > info.height) {
            return Err(read_error(format!(
                "{rows} rows from row {y0} were asked of an image with {} rows",
                info.height
            )));
        }
        // `open` limits a page to 100,000 pixels a side.
        let step = to_usize(info.channels.count())?;
        let row_samples = to_usize(u64::from(info.width) * info.channels.count())?;
        let row_bytes =
            to_usize(u64::from(info.width) * info.channels.count() * info.depth.bytes())?;
        Ok(Shape {
            height: info.height,
            step,
            row_samples,
            row_bytes,
            depth: info.depth,
            compression: info.compression,
        })
    }

    /// `permit` is a large-strip permit the caller took ahead of the read,
    /// if it took one; the first large strip decoded uses it.
    fn read_into(
        &mut self,
        page: usize,
        y0: u32,
        rows: u32,
        mut out: Out<'_>,
        permit: &mut Option<StripPermit>,
    ) -> Result<(), IoError> {
        let shape = self.shape(page, y0, rows)?;
        if out.depth() != shape.depth {
            return Err(read_error(
                "its samples are not of the size that was asked for",
            ));
        }
        if (rows as usize).checked_mul(shape.row_samples) != Some(out.len()) {
            return Err(read_error(
                "the space given for the rows is not the size of the rows",
            ));
        }
        if rows == 0 {
            return Ok(());
        }
        let Some(rows_per_strip) = self.layouts[page].as_ref().map(|l| l.rows_per_strip) else {
            return Err(read_error("that page cannot be read"));
        };

        let end = y0 + rows;
        for strip in (y0 / rows_per_strip)..=((end - 1) / rows_per_strip) {
            // At most the page's height, so none of this overflows.
            let first_row = strip * rows_per_strip;
            let from = y0.max(first_row);
            let to = end.min(first_row.saturating_add(rows_per_strip));
            let skip = (from - first_row) as usize * shape.row_bytes;
            let dest =
                (from - y0) as usize * shape.row_samples..(to - y0) as usize * shape.row_samples;
            let strip = strip as usize;
            match shape.compression {
                Compression::None => self.read_plain(page, strip, skip, &mut out, dest)?,
                Compression::Lzw { predictor2 } => {
                    let strip_rows = rows_per_strip.min(shape.height - first_row);
                    self.decode_strip(page, strip, strip_rows, predictor2, &shape, permit)?;
                    let Some(cached) = &self.cached else {
                        return Err(IoError::Truncated);
                    };
                    let bytes = &cached.data[skip..];
                    match &mut out {
                        Out::U8(v) => {
                            let v = &mut v[dest];
                            v.copy_from_slice(&bytes[..v.len()]);
                        }
                        Out::U16(v) => {
                            for (sample, pair) in v[dest].iter_mut().zip(bytes.as_chunks::<2>().0) {
                                *sample = u16::from_ne_bytes(*pair);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Reads rows of an uncompressed strip straight from the file, starting
    /// `skip` bytes into the strip, into `out[dest]`.
    fn read_plain(
        &mut self,
        page: usize,
        strip: usize,
        skip: usize,
        out: &mut Out<'_>,
        dest: std::ops::Range<usize>,
    ) -> Result<(), IoError> {
        let Some(layout) = &self.layouts[page] else {
            return Err(read_error("that page cannot be read"));
        };
        // `open` checked that the strip holds all its rows inside the file.
        let offset = u64::from(layout.offsets[strip]) + skip as u64;
        if self.position != Some(offset) {
            self.position = None;
            self.reader.seek(SeekFrom::Start(offset))?;
        }
        self.position = None;
        let read = match out {
            Out::U8(v) => {
                let v = &mut v[dest];
                self.reader.read_exact(v).map_err(IoError::from_read)?;
                v.len()
            }
            Out::U16(v) => {
                let v = &mut v[dest];
                let big_endian = self.big_endian;
                self.scratch.resize(CHUNK, 0);
                for part in v.chunks_mut(CHUNK / 2) {
                    let bytes = &mut self.scratch[..part.len() * 2];
                    self.reader.read_exact(bytes).map_err(IoError::from_read)?;
                    for (sample, pair) in part.iter_mut().zip(bytes.as_chunks::<2>().0) {
                        let pair = *pair;
                        *sample = if big_endian {
                            u16::from_be_bytes(pair)
                        } else {
                            u16::from_le_bytes(pair)
                        };
                    }
                }
                v.len() * 2
            }
        };
        self.position = Some(offset + read as u64);
        Ok(())
    }

    /// Makes `strip` of `page` the cached strip, decoding it if it is not.
    ///
    /// A strip above `LARGE_STRIP_BYTES` needs the process-wide permit:
    /// the one this reader holds, or `ready` if the caller took one ahead,
    /// or a new one. If another reader has it, this returns `Busy` at once
    /// and allocates nothing. A failed decode leaves no strip cached and no
    /// permit held.
    fn decode_strip(
        &mut self,
        page: usize,
        strip: usize,
        strip_rows: u32,
        predictor2: bool,
        shape: &Shape,
        ready: &mut Option<StripPermit>,
    ) -> Result<(), IoError> {
        if self
            .cached
            .as_ref()
            .is_some_and(|c| c.page == page && c.strip == strip)
        {
            return Ok(());
        }
        let Some(layout) = &self.layouts[page] else {
            return Err(read_error("that page cannot be read"));
        };
        let offset = u64::from(layout.offsets[strip]);
        let byte_count = to_usize(u64::from(layout.byte_counts[strip]))?;
        // Bounded by the page limits `open` enforced.
        let decoded = to_usize(u64::from(strip_rows) * shape.row_bytes as u64)?;
        let large = decoded as u64 > LARGE_STRIP_BYTES;

        // The permit comes first: before the old strip is given up and
        // before anything is allocated.
        let holds_permit = self.cached.as_ref().is_some_and(|c| c.permit.is_some());
        let new_permit = if large && !holds_permit {
            match ready.take() {
                Some(permit) => Some(permit),
                None => Some(try_large_strip_permit().ok_or(IoError::Busy)?),
            }
        } else {
            None
        };

        let (mut data, old_permit) = match self.cached.take() {
            Some(old) => (old.data, old.permit),
            None => (Vec::new(), None),
        };
        // The old buffer is reused when it fits; a large one is not kept
        // for a small strip. Either way it is freed before a new one is
        // allocated, and before the permit is given back.
        let reuse =
            data.capacity() >= decoded && (large || data.capacity() as u64 <= LARGE_STRIP_BYTES);
        if !reuse {
            data = Vec::new();
        }
        let permit = if large {
            new_permit.or(old_permit)
        } else {
            // The large buffer, if there was one, is gone: the permit goes
            // back now, not after the small strip has been decoded.
            drop(old_permit);
            None
        };
        let mut next = CachedStrip {
            page,
            strip,
            data,
            permit,
        };
        // From here an early return drops `next`: buffer first, then permit.

        self.position = None;
        self.reader.seek(SeekFrom::Start(offset))?;
        self.scratch.resize(CHUNK, 0);
        inflate(
            &mut self.reader,
            byte_count,
            &mut self.scratch,
            &mut next.data,
            decoded,
        )?;

        if shape.depth == SampleDepth::U16 && self.big_endian != cfg!(target_endian = "big") {
            for pair in next.data.as_chunks_mut::<2>().0 {
                pair.swap(0, 1);
            }
        }
        if predictor2 {
            for row in next.data.chunks_exact_mut(shape.row_bytes) {
                undo_predictor(row, shape.step, shape.depth);
            }
        }
        self.cached = Some(next);
        Ok(())
    }
}

/// Lengthens `out` (with zeros) towards `expected` bytes. While it holds
/// less than `GROW_ONCE_BYTES` of decoded data it goes to the first size if
/// it is empty and otherwise to twice its length, never past
/// `GROW_ONCE_BYTES`. Once it holds that much real data it goes straight to
/// `expected`, in one step.
fn grow(out: &mut Vec<u8>, expected: usize) -> Result<(), IoError> {
    let target = if out.len() >= GROW_ONCE_BYTES {
        expected
    } else {
        out.len()
            .saturating_mul(2)
            .clamp(FIRST_DECODED_BYTES, GROW_ONCE_BYTES)
            .min(expected)
    };
    if target > out.capacity() {
        out.try_reserve_exact(target - out.len())
            .map_err(no_memory)?;
    }
    out.resize(target, 0);
    Ok(())
}

/// Decodes one LZW strip of `byte_count` bytes, from where the reader
/// stands, into `out`, which ends exactly `expected` bytes long. Never
/// produces more than that; a strip that ends before is an error.
///
/// `out` grows as decoded bytes arrive (see `grow`), so a strip that holds
/// little costs little whatever the file says it holds, and a genuine large
/// strip never has two buffers of nearly its own size alive at once.
fn inflate<R: Read>(
    reader: &mut R,
    byte_count: usize,
    scratch: &mut [u8],
    out: &mut Vec<u8>,
    expected: usize,
) -> Result<(), IoError> {
    out.clear();
    if expected == 0 {
        return Ok(());
    }
    // Stops as soon as `out` is full, without looking at what follows.
    let mut decoder = Configuration::with_tiff_size_switch(BitOrder::Msb, 8)
        .with_yield_on_full_buffer(true)
        .build();
    let mut left = byte_count;
    let mut filled = 0;
    grow(out, expected)?;
    loop {
        let n = left.min(scratch.len());
        reader
            .read_exact(&mut scratch[..n])
            .map_err(IoError::from_read)?;
        left -= n;
        let mut input = &scratch[..n];
        loop {
            let result = decoder.decode_bytes(input, &mut out[filled..]);
            input = &input[result.consumed_in..];
            filled += result.consumed_out;
            if filled == expected {
                return Ok(());
            }
            match result.status {
                Err(_) => return Err(read_error("its image data is damaged")),
                // The strip says it is over, with rows still missing.
                Ok(LzwStatus::Done) => return Err(IoError::Truncated),
                Ok(LzwStatus::Ok | LzwStatus::NoProgress) => {}
            }
            if filled == out.len() {
                // Everything so far was real data: make room for more.
                grow(out, expected)?;
                continue;
            }
            if input.is_empty() && left > 0 {
                break; // fetch the next piece of the strip
            }
            // Either there is input left to offer again, or the strip's
            // bytes have all been handed over and the decoder is being
            // asked (with no input) for what it still holds. Both must get
            // somewhere, or the strip is short.
            if result.consumed_in == 0 && result.consumed_out == 0 {
                return Err(IoError::Truncated);
            }
        }
    }
}

/// Undoes TIFF predictor 2 on one row of native-endian samples: each sample
/// was stored as the difference from the same channel one pixel to the left.
fn undo_predictor(row: &mut [u8], step: usize, depth: SampleDepth) {
    match depth {
        SampleDepth::U8 => {
            for i in step..row.len() {
                row[i] = row[i].wrapping_add(row[i - step]);
            }
        }
        SampleDepth::U16 => {
            let step = step * 2;
            for i in (step..row.len().saturating_sub(1)).step_by(2) {
                let left = u16::from_ne_bytes([row[i - step], row[i - step + 1]]);
                let here = u16::from_ne_bytes([row[i], row[i + 1]]);
                row[i..i + 2].copy_from_slice(&here.wrapping_add(left).to_ne_bytes());
            }
        }
    }
}
