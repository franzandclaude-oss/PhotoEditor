//! Writing a TIFF, a band of rows at a time (plan, Task 10): one strip per
//! 64 rows, uncompressed or LZW, with the colour profile, the resolution and
//! the photo's details. Little-endian, chunky (pixel-interleaved) samples.
//!
//! The strips are written as they arrive; the directory is written last and
//! the header is pointed at it, so no whole image is ever held. Whole strips
//! that arrive together are compressed in parallel and written in order.

use crate::IoError;
use crate::limits::{MAX_PIXELS, MAX_SIDE};
use crate::meta::{ExportMeta, build_xmp, set};
use crate::tiff_read::{Channels, SampleDepth, Samples};
use rayon::prelude::*;
use std::borrow::Cow;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use weezl::BitOrder;
use weezl::encode::Encoder;

/// Rows in each strip but the last.
const ROWS_PER_STRIP: u32 = 64;

/// How to write the file.
#[derive(Clone, Debug, PartialEq)]
pub struct TiffWriteOpts {
    pub width: u32,
    pub height: u32,
    pub channels: Channels,
    pub depth: SampleDepth,
    pub lzw: bool,
    /// The profile the pixels are in, stored as it is.
    pub icc: Option<Vec<u8>>,
    /// Pixels per inch.
    pub ppi: Option<f32>,
    /// Details to record. `None` or empty: none are written.
    pub meta: Option<ExportMeta>,
}

/// A TIFF being written. Rows go in with [`write_rows`], whole rows in
/// order; [`finish`] writes the directory once every row is in.
///
/// [`write_rows`]: TiffWriter::write_rows
/// [`finish`]: TiffWriter::finish
pub struct TiffWriter {
    out: BufWriter<File>,
    opts: TiffWriteOpts,
    /// Bytes written so far: where the next byte goes.
    at: u64,
    /// Rows written, or waiting in `pending`.
    rows: u32,
    /// Samples of rows not yet making a whole strip, as file bytes.
    pending: Vec<u8>,
    strip_offsets: Vec<u32>,
    strip_counts: Vec<u32>,
}

fn write_error(why: &str) -> IoError {
    IoError::Write(why.to_string())
}

/// The file would not fit the 4 GB a TIFF's offsets can reach.
fn too_large() -> IoError {
    write_error("the file would be larger than a TIFF can hold (4 GB)")
}

impl TiffWriter {
    /// Starts the file. Refuses a side of 0 or a size beyond the reader's
    /// own limits.
    pub fn create(file: File, opts: TiffWriteOpts) -> Result<Self, IoError> {
        let pixels = u64::from(opts.width) * u64::from(opts.height);
        if opts.width == 0 || opts.height == 0 {
            return Err(write_error("an image needs at least one pixel each way"));
        }
        if opts.width > MAX_SIDE || opts.height > MAX_SIDE || pixels > MAX_PIXELS {
            return Err(write_error("the image is larger than the app works with"));
        }
        let mut out = BufWriter::new(file);
        // The header: little-endian, the magic number, and the place of the
        // directory, filled in by `finish`.
        out.write_all(b"II\x2a\x00\0\0\0\0")?;
        Ok(TiffWriter {
            out,
            opts,
            at: 8,
            rows: 0,
            pending: Vec::new(),
            strip_offsets: Vec::new(),
            strip_counts: Vec::new(),
        })
    }

    fn samples_per_pixel(&self) -> u16 {
        match self.opts.channels {
            Channels::Gray => 1,
            Channels::Rgb => 3,
        }
    }

    fn bytes_per_sample(&self) -> usize {
        match self.opts.depth {
            SampleDepth::U8 => 1,
            SampleDepth::U16 => 2,
        }
    }

    fn row_bytes(&self) -> usize {
        self.opts.width as usize * usize::from(self.samples_per_pixel()) * self.bytes_per_sample()
    }

    /// Adds whole rows, in order.
    pub fn write_rows(&mut self, rows: &Samples) -> Result<(), IoError> {
        let row_samples = self.opts.width as usize * usize::from(self.samples_per_pixel());
        let n = rows.len();
        if n == 0 || !n.is_multiple_of(row_samples) {
            return Err(write_error("rows must be whole"));
        }
        let count = (n / row_samples) as u64;
        if u64::from(self.rows) + count > u64::from(self.opts.height) {
            return Err(write_error("more rows than the image has"));
        }
        match (rows, self.opts.depth) {
            (Samples::U8(v), SampleDepth::U8) => self.pending.extend_from_slice(v),
            (Samples::U16(v), SampleDepth::U16) => {
                self.pending.reserve(v.len() * 2);
                for s in v {
                    self.pending.extend_from_slice(&s.to_le_bytes());
                }
            }
            _ => return Err(write_error("the samples are not the file's depth")),
        }
        self.rows += count as u32;
        let strip = self.row_bytes() * ROWS_PER_STRIP as usize;
        let whole = self.pending.len() / strip * strip;
        if whole > 0 {
            let rest = self.pending.split_off(whole);
            let ready = std::mem::replace(&mut self.pending, rest);
            let lzw = self.opts.lzw;
            let encoded: Vec<Result<Cow<[u8]>, IoError>> = ready
                .par_chunks(strip)
                .map(|bytes| encode(lzw, bytes))
                .collect();
            for data in encoded {
                self.put_strip(&data?)?;
            }
        }
        Ok(())
    }

    /// Writes one strip as it is.
    fn put_strip(&mut self, data: &[u8]) -> Result<(), IoError> {
        let offset = u32::try_from(self.at).map_err(|_| too_large())?;
        let count = u32::try_from(data.len()).map_err(|_| too_large())?;
        self.out.write_all(data)?;
        self.at += data.len() as u64;
        self.strip_offsets.push(offset);
        self.strip_counts.push(count);
        Ok(())
    }

    /// Writes the last strip and the directory. An error if any row is
    /// missing: a short file is never left looking finished.
    pub fn finish(mut self) -> Result<(), IoError> {
        if self.rows != self.opts.height {
            return Err(write_error("not every row was written"));
        }
        if !self.pending.is_empty() {
            let last = std::mem::take(&mut self.pending);
            let data = encode(self.opts.lzw, &last)?;
            self.put_strip(&data)?;
        }
        // The directory starts on a word boundary.
        if self.at % 2 == 1 {
            self.out.write_all(&[0])?;
            self.at += 1;
        }
        let directory = self.directory();
        let ifd_at = u32::try_from(self.at).map_err(|_| too_large())?;
        let bytes = encode_directory(ifd_at, &directory).ok_or_else(too_large)?;
        self.out.write_all(&bytes)?;
        self.out.seek(SeekFrom::Start(4))?;
        self.out.write_all(&ifd_at.to_le_bytes())?;
        self.out.flush()?;
        Ok(())
    }

    /// Every field of the directory, in tag order.
    fn directory(&self) -> Vec<Field> {
        let spp = self.samples_per_pixel();
        let bits = (self.bytes_per_sample() * 8) as u16;
        let meta = self.opts.meta.as_ref().filter(|m| !m.is_empty());
        let mut fields = vec![
            Field::longs(256, &[self.opts.width]),
            Field::longs(257, &[self.opts.height]),
            Field::shorts(258, &vec![bits; usize::from(spp)]),
            Field::shorts(259, &[if self.opts.lzw { 5 } else { 1 }]),
            Field::shorts(262, &[if spp == 1 { 1 } else { 2 }]),
        ];
        if let Some(camera) = meta.and_then(|m| set(&m.camera)) {
            fields.push(Field::ascii(272, &camera));
        }
        fields.push(Field::longs(273, &self.strip_offsets));
        fields.push(Field::shorts(277, &[spp]));
        fields.push(Field::longs(278, &[ROWS_PER_STRIP]));
        fields.push(Field::longs(279, &self.strip_counts));
        let ppi = self.opts.ppi.filter(|p| p.is_finite() && *p > 0.0);
        if let Some(ppi) = ppi {
            let rational = rational(ppi);
            fields.push(Field::rational(282, rational));
            fields.push(Field::rational(283, rational));
        }
        fields.push(Field::shorts(284, &[1]));
        if ppi.is_some() {
            fields.push(Field::shorts(296, &[2]));
        }
        fields.push(Field::ascii(305, "PhotoEditor"));
        if let Some(meta) = meta {
            fields.push(Field::bytes(700, BYTE, build_xmp(meta).into_bytes()));
            if let Some(copyright) = set(&meta.copyright) {
                fields.push(Field::ascii(33432, &copyright));
            }
        }
        if let Some(icc) = self.opts.icc.as_ref().filter(|icc| !icc.is_empty()) {
            fields.push(Field::bytes(34675, UNDEFINED, icc.clone()));
        }
        fields
    }
}

/// One strip as stored: LZW-compressed, or as it is.
fn encode(lzw: bool, bytes: &[u8]) -> Result<Cow<'_, [u8]>, IoError> {
    if !lzw {
        return Ok(Cow::Borrowed(bytes));
    }
    Encoder::with_tiff_size_switch(BitOrder::Msb, 8)
        .encode(bytes)
        .map(Cow::Owned)
        .map_err(|err| write_error(&err.to_string()))
}

const BYTE: u16 = 1;
const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const UNDEFINED: u16 = 7;

/// One directory entry: its tag, type, count and value bytes.
struct Field {
    tag: u16,
    kind: u16,
    count: u32,
    value: Vec<u8>,
}

impl Field {
    fn shorts(tag: u16, values: &[u16]) -> Self {
        Field {
            tag,
            kind: SHORT,
            count: values.len() as u32,
            value: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
        }
    }

    fn longs(tag: u16, values: &[u32]) -> Self {
        Field {
            tag,
            kind: LONG,
            count: values.len() as u32,
            value: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
        }
    }

    fn rational(tag: u16, (num, den): (u32, u32)) -> Self {
        let mut value = num.to_le_bytes().to_vec();
        value.extend_from_slice(&den.to_le_bytes());
        Field {
            tag,
            kind: RATIONAL,
            count: 1,
            value,
        }
    }

    /// Text, ending in a NUL as TIFF asks.
    fn ascii(tag: u16, text: &str) -> Self {
        let mut value = text.as_bytes().to_vec();
        value.push(0);
        Field {
            tag,
            kind: ASCII,
            count: value.len() as u32,
            value,
        }
    }

    fn bytes(tag: u16, kind: u16, value: Vec<u8>) -> Self {
        Field {
            tag,
            kind,
            count: value.len() as u32,
            value,
        }
    }
}

/// Pixels per inch as a fraction, to a thousandth.
fn rational(ppi: f32) -> (u32, u32) {
    let thousandths = (f64::from(ppi) * 1000.0)
        .round()
        .clamp(1.0, f64::from(u32::MAX));
    (thousandths as u32, 1000)
}

/// The directory at `at`: its entries, then the values too long to sit in
/// an entry, each on a word boundary. `None` past 4 GB.
fn encode_directory(at: u32, fields: &[Field]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(&(fields.len() as u16).to_le_bytes());
    let table_len = 2 + fields.len() * 12 + 4;
    let mut extra: Vec<u8> = Vec::new();
    for field in fields {
        out.extend_from_slice(&field.tag.to_le_bytes());
        out.extend_from_slice(&field.kind.to_le_bytes());
        out.extend_from_slice(&field.count.to_le_bytes());
        if field.value.len() <= 4 {
            let mut inline = field.value.clone();
            inline.resize(4, 0);
            out.extend_from_slice(&inline);
        } else {
            let offset = u64::from(at) + (table_len + extra.len()) as u64;
            out.extend_from_slice(&u32::try_from(offset).ok()?.to_le_bytes());
            extra.extend_from_slice(&field.value);
            if extra.len() % 2 == 1 {
                extra.push(0);
            }
        }
    }
    // No next directory.
    out.extend_from_slice(&0u32.to_le_bytes());
    u32::try_from(u64::from(at) + (out.len() + extra.len()) as u64).ok()?;
    out.extend_from_slice(&extra);
    Some(out)
}
