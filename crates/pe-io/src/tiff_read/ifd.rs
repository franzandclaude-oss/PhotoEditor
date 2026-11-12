//! A first, distrustful pass over the raw directories (IFDs) of a TIFF file.
//!
//! This pass exists so that every count, offset and length is checked
//! against the real length of the file before any buffer is sized from it. It keeps only the handful of entries the reader uses,
//! so a directory padded with thousands of entries costs no memory.

use crate::IoError;
use crate::limits::MAX_PAGES;
use std::io::{Read, Seek, SeekFrom};

pub(crate) const IMAGE_WIDTH: u16 = 256;
pub(crate) const IMAGE_LENGTH: u16 = 257;
pub(crate) const BITS_PER_SAMPLE: u16 = 258;
pub(crate) const COMPRESSION: u16 = 259;
pub(crate) const PHOTOMETRIC: u16 = 262;
pub(crate) const FILL_ORDER: u16 = 266;
pub(crate) const STRIP_OFFSETS: u16 = 273;
pub(crate) const SAMPLES_PER_PIXEL: u16 = 277;
pub(crate) const ROWS_PER_STRIP: u16 = 278;
pub(crate) const STRIP_BYTE_COUNTS: u16 = 279;
pub(crate) const X_RESOLUTION: u16 = 282;
pub(crate) const PLANAR_CONFIGURATION: u16 = 284;
pub(crate) const RESOLUTION_UNIT: u16 = 296;
pub(crate) const SOFTWARE: u16 = 305;
pub(crate) const PREDICTOR: u16 = 317;
pub(crate) const TILE_WIDTH: u16 = 322;
pub(crate) const TILE_LENGTH: u16 = 323;
pub(crate) const TILE_OFFSETS: u16 = 324;
pub(crate) const TILE_BYTE_COUNTS: u16 = 325;
pub(crate) const EXTRA_SAMPLES: u16 = 338;
pub(crate) const SAMPLE_FORMAT: u16 = 339;
pub(crate) const XMP: u16 = 700;
pub(crate) const ICC_PROFILE: u16 = 34675;

/// The only tags kept from a directory.
const WANTED: [u16; 23] = [
    IMAGE_WIDTH,
    IMAGE_LENGTH,
    BITS_PER_SAMPLE,
    COMPRESSION,
    PHOTOMETRIC,
    FILL_ORDER,
    STRIP_OFFSETS,
    SAMPLES_PER_PIXEL,
    ROWS_PER_STRIP,
    STRIP_BYTE_COUNTS,
    X_RESOLUTION,
    PLANAR_CONFIGURATION,
    RESOLUTION_UNIT,
    SOFTWARE,
    PREDICTOR,
    TILE_WIDTH,
    TILE_LENGTH,
    TILE_OFFSETS,
    TILE_BYTE_COUNTS,
    EXTRA_SAMPLES,
    SAMPLE_FORMAT,
    XMP,
    ICC_PROFILE,
];

const TYPE_BYTE: u16 = 1;
const TYPE_SHORT: u16 = 3;
const TYPE_LONG: u16 = 4;
const TYPE_RATIONAL: u16 = 5;

/// One directory entry as it lies in the file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RawEntry {
    pub tag: u16,
    pub typ: u16,
    pub count: u32,
    /// The value itself when it fits in four bytes, otherwise its offset.
    pub value: [u8; 4],
}

impl RawEntry {
    /// Size in bytes of one value of this entry's type, if the type is known.
    fn value_size(&self) -> Option<u64> {
        match self.typ {
            1 | 2 | 6 | 7 => Some(1),
            3 | 8 => Some(2),
            4 | 9 | 11 | 13 => Some(4),
            5 | 10 | 12 => Some(8),
            _ => None,
        }
    }

    /// Whether the values are single bytes (text, a profile, an XMP packet).
    pub(crate) fn is_bytes(&self) -> bool {
        self.value_size() == Some(1)
    }

    /// Total size of the entry's values in bytes.
    pub(crate) fn byte_len(&self) -> Option<u64> {
        // 8 × u32::MAX cannot overflow a u64.
        self.value_size().map(|size| size * u64::from(self.count))
    }
}

/// The kept entries of one directory.
#[derive(Debug)]
pub(crate) struct RawIfd {
    /// Where the directory lies in the file.
    pub offset: u64,
    entries: Vec<RawEntry>,
}

impl RawIfd {
    pub(crate) fn get(&self, tag: u16) -> Option<&RawEntry> {
        self.entries.iter().find(|e| e.tag == tag)
    }

    pub(crate) fn has(&self, tag: u16) -> bool {
        self.get(tag).is_some()
    }
}

/// The page chain of a file, with what is needed to read values from it.
#[derive(Debug)]
pub(crate) struct RawFile {
    pub big_endian: bool,
    /// Length of the file in bytes.
    pub len: u64,
    pub ifds: Vec<RawIfd>,
}

impl RawFile {
    /// Reads the header and walks the page chain.
    pub(crate) fn read<R: Read + Seek>(r: &mut R) -> Result<Self, IoError> {
        let not_a_tiff = || IoError::Read("it is not a TIFF file".to_string());
        let len = r.seek(SeekFrom::End(0))?;
        if len < 8 {
            return Err(not_a_tiff());
        }
        r.seek(SeekFrom::Start(0))?;
        let mut header = [0u8; 8];
        r.read_exact(&mut header).map_err(IoError::from_read)?;
        let big_endian = match &header[0..2] {
            b"II" => false,
            b"MM" => true,
            _ => return Err(not_a_tiff()),
        };
        let mut file = RawFile {
            big_endian,
            len,
            ifds: Vec::new(),
        };
        match file.u16([header[2], header[3]]) {
            42 => {}
            43 => {
                return Err(IoError::Unsupported {
                    found: "a BigTIFF file".to_string(),
                });
            }
            _ => return Err(not_a_tiff()),
        }

        let mut next = u64::from(file.u32([header[4], header[5], header[6], header[7]]));
        while next != 0 {
            if file.ifds.iter().any(|ifd| ifd.offset == next) {
                return Err(IoError::Read(
                    "its list of pages loops back on itself".to_string(),
                ));
            }
            if file.ifds.len() == MAX_PAGES {
                return Err(IoError::Unsupported {
                    found: format!(
                        "a file with {} or more pages (at most {MAX_PAGES} can be opened)",
                        MAX_PAGES + 1
                    ),
                });
            }
            let (ifd, following) = file.read_ifd(r, next)?;
            file.ifds.push(ifd);
            next = following;
        }
        if file.ifds.is_empty() {
            return Err(IoError::Read("it contains no images".to_string()));
        }
        Ok(file)
    }

    /// Reads the directory at `offset`; returns it and the offset of the next.
    fn read_ifd<R: Read + Seek>(&self, r: &mut R, offset: u64) -> Result<(RawIfd, u64), IoError> {
        // `offset` came from a u32, so none of this can overflow.
        if offset + 2 > self.len {
            return Err(IoError::Truncated);
        }
        r.seek(SeekFrom::Start(offset))?;
        let mut two = [0u8; 2];
        r.read_exact(&mut two).map_err(IoError::from_read)?;
        let count = u64::from(self.u16(two));
        if offset + 2 + count * 12 + 4 > self.len {
            return Err(IoError::Truncated);
        }

        let mut entries: Vec<RawEntry> = Vec::new();
        let mut raw = [0u8; 12];
        for _ in 0..count {
            r.read_exact(&mut raw).map_err(IoError::from_read)?;
            let entry = RawEntry {
                tag: self.u16([raw[0], raw[1]]),
                typ: self.u16([raw[2], raw[3]]),
                count: self.u32([raw[4], raw[5], raw[6], raw[7]]),
                value: [raw[8], raw[9], raw[10], raw[11]],
            };
            if !WANTED.contains(&entry.tag) {
                continue;
            }
            // A repeated tag replaces the earlier one, so the list never
            // grows beyond the tags that are wanted.
            match entries.iter_mut().find(|e| e.tag == entry.tag) {
                Some(seen) => *seen = entry,
                None => entries.push(entry),
            }
        }
        let mut four = [0u8; 4];
        r.read_exact(&mut four).map_err(IoError::from_read)?;
        Ok((RawIfd { offset, entries }, u64::from(self.u32(four))))
    }

    fn u16(&self, bytes: [u8; 2]) -> u16 {
        if self.big_endian {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        }
    }

    fn u32(&self, bytes: [u8; 4]) -> u32 {
        if self.big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        }
    }

    /// The value of an entry holding exactly one BYTE, SHORT or LONG.
    pub(crate) fn scalar(&self, entry: &RawEntry) -> Option<u32> {
        if entry.count != 1 {
            return None;
        }
        let v = entry.value;
        match entry.typ {
            TYPE_BYTE => Some(u32::from(v[0])),
            TYPE_SHORT => Some(u32::from(self.u16([v[0], v[1]]))),
            TYPE_LONG => Some(self.u32(v)),
            _ => None,
        }
    }

    /// Where an entry's values lie when they do not fit in the entry itself.
    /// An entry whose values would run past the end of the file is an error.
    pub(crate) fn data_offset(&self, entry: &RawEntry) -> Result<Option<u64>, IoError> {
        let bytes = entry
            .byte_len()
            .ok_or_else(|| IoError::Read("it uses a tag type that is not known".to_string()))?;
        if bytes <= 4 {
            return Ok(None);
        }
        let offset = u64::from(self.u32(entry.value));
        // Both are far below 2^36, so the sum cannot overflow.
        if offset + bytes > self.len {
            return Err(IoError::Truncated);
        }
        Ok(Some(offset))
    }

    /// The numerator and denominator of an entry holding exactly one
    /// RATIONAL. `None` for anything else, or if it cannot be read.
    pub(crate) fn rational<R: Read + Seek>(
        &self,
        r: &mut R,
        entry: &RawEntry,
    ) -> Option<(u32, u32)> {
        if entry.typ != TYPE_RATIONAL || entry.count != 1 {
            return None;
        }
        let offset = self.data_offset(entry).ok()??;
        let mut raw = [0u8; 8];
        r.seek(SeekFrom::Start(offset)).ok()?;
        r.read_exact(&mut raw).ok()?;
        Some((
            self.u32([raw[0], raw[1], raw[2], raw[3]]),
            self.u32([raw[4], raw[5], raw[6], raw[7]]),
        ))
    }

    /// All values of a BYTE, SHORT or LONG entry.
    ///
    /// The values are known to lie inside the file before anything is
    /// allocated, so the memory used is bounded by the file's real size.
    pub(crate) fn unsigned_list<R: Read + Seek>(
        &self,
        r: &mut R,
        entry: &RawEntry,
    ) -> Result<Vec<u32>, IoError> {
        if !matches!(entry.typ, TYPE_BYTE | TYPE_SHORT | TYPE_LONG) {
            return Err(IoError::Read(
                "a tag holds a kind of value it should not".to_string(),
            ));
        }
        let size = match entry.typ {
            TYPE_BYTE => 1,
            TYPE_SHORT => 2,
            _ => 4,
        };
        let count = usize::try_from(entry.count).map_err(|_| IoError::Truncated)?;
        let decode = |bytes: &[u8]| -> Result<Vec<u32>, IoError> {
            let mut out = Vec::new();
            out.try_reserve_exact(count).map_err(no_memory)?;
            out.extend(bytes.chunks_exact(size).take(count).map(|c| match size {
                1 => u32::from(c[0]),
                2 => u32::from(self.u16([c[0], c[1]])),
                _ => self.u32([c[0], c[1], c[2], c[3]]),
            }));
            Ok(out)
        };
        match self.data_offset(entry)? {
            None => decode(&entry.value),
            Some(offset) => {
                let len = count.checked_mul(size).ok_or(IoError::Truncated)?;
                let mut raw = Vec::new();
                raw.try_reserve_exact(len).map_err(no_memory)?;
                raw.resize(len, 0);
                r.seek(SeekFrom::Start(offset))?;
                r.read_exact(&mut raw).map_err(IoError::from_read)?;
                decode(&raw)
            }
        }
    }
}

/// The error for an allocation the system refused.
pub(crate) fn no_memory(_: std::collections::TryReserveError) -> IoError {
    IoError::TooLarge("there is not enough free memory".to_string())
}
