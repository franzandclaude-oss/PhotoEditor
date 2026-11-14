//! Opening a TIFF file (structure, page roles, metadata) and reading its
//! pixels.
//!
//! Opening (`ifd`, `pages`) reads the raw directories and checks every size
//! the file declares against the limits and the file's real length. Nothing
//! is read, and nothing allocated, from a size that has not passed. Pixel
//! reading (`pixels`) then works only from those checked values.

mod ifd;
mod pages;
mod pixels;

pub use pages::{Channels, Compression, PageInfo, PageRole, SampleDepth};
pub use pixels::{
    LARGE_STRIP_BYTES, Samples, StripPermit, large_strip_in_use, try_large_strip_permit,
};

use crate::{IoError, SilverFastInfo, parse_silverfast_xmp};
use ifd::{RawFile, RawIfd};
use pages::StripLayout;
use pixels::CachedStrip;
use std::fmt;
use std::io::{Read, Seek, SeekFrom};

/// Metadata of a scan, taken from its image page.
#[derive(Debug, Clone, PartialEq)]
pub struct ScanMeta {
    /// The embedded ICC profile, byte for byte.
    pub icc: Option<Vec<u8>>,
    /// The embedded XMP packet.
    pub xmp: Option<String>,
    /// What SilverFast recorded in the XMP packet, if it wrote the file.
    pub silverfast: Option<SilverFastInfo>,
    /// Resolution in pixels per inch, when the file states a usable one.
    pub dpi: Option<f32>,
    /// The program that wrote the file.
    pub software: Option<String>,
}

/// An opened TIFF file whose structure has been validated.
pub struct TiffSource<R: Read + Seek> {
    reader: R,
    /// Byte order of the file, for 16-bit samples.
    big_endian: bool,
    pages: Vec<PageInfo>,
    /// Checked strip positions per page, for pixel reading; `None` for a
    /// page that cannot be read.
    layouts: Vec<Option<StripLayout>>,
    meta: ScanMeta,
    image: usize,
    infrared: Option<usize>,
    /// Where the reader stands, when that is known. Saves a seek (which
    /// would throw away a `BufReader`'s buffer) between adjacent strips.
    position: Option<u64>,
    /// The most recently decoded LZW strip.
    cached: Option<CachedStrip>,
    /// Reused for file bytes on their way to being samples.
    scratch: Vec<u8>,
}

impl<R: Read + Seek> fmt::Debug for TiffSource<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TiffSource")
            .field("pages", &self.pages)
            .field("meta", &self.meta)
            .finish_non_exhaustive()
    }
}

impl<R: Read + Seek> TiffSource<R> {
    /// Opens a TIFF file and validates its structure. No pixels are read.
    ///
    /// Everything the file declares is checked before memory is allocated
    /// for it, so a small file claiming to be enormous is refused cheaply.
    pub fn open(mut reader: R) -> Result<Self, IoError> {
        let file = RawFile::read(&mut reader)?;
        let classified = pages::classify(&file, &mut reader)?;
        let image_dir = &file.ifds[classified.image];
        let meta = read_meta(&file, &mut reader, image_dir)?;

        Ok(TiffSource {
            reader,
            big_endian: file.big_endian,
            pages: classified.pages,
            layouts: classified.layouts,
            meta,
            image: classified.image,
            infrared: classified.infrared,
            position: None,
            cached: None,
            scratch: Vec::new(),
        })
    }

    /// Every page of the file, in file order.
    pub fn pages(&self) -> &[PageInfo] {
        &self.pages
    }

    /// Metadata of the image page.
    pub fn meta(&self) -> &ScanMeta {
        &self.meta
    }

    /// The photograph itself: the page whose role is `Image`.
    pub fn image_page(&self) -> &PageInfo {
        &self.pages[self.image]
    }

    /// The infrared page, if the file has one.
    pub fn ir_page(&self) -> Option<&PageInfo> {
        self.infrared.map(|index| &self.pages[index])
    }
}

/// Reads the metadata of the image page straight from its directory.
fn read_meta<R: Read + Seek>(file: &RawFile, r: &mut R, dir: &RawIfd) -> Result<ScanMeta, IoError> {
    let icc = tag_bytes(file, r, dir, ifd::ICC_PROFILE)?;
    let xmp = tag_bytes(file, r, dir, ifd::XMP)?.map(|bytes| match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
    });
    let software = tag_bytes(file, r, dir, ifd::SOFTWARE)?.and_then(|bytes| {
        let text = bytes.split(|&b| b == 0).next().unwrap_or_default();
        let text = String::from_utf8_lossy(text).trim().to_string();
        (!text.is_empty()).then_some(text)
    });
    let silverfast = xmp.as_deref().and_then(parse_silverfast_xmp);
    let dpi = resolution(file, r, dir);

    Ok(ScanMeta {
        icc,
        xmp,
        silverfast,
        dpi,
        software,
    })
}

/// The bytes of a metadata tag. Its length is checked against the limit and
/// the end of the file first; then it is read into one buffer of that length.
fn tag_bytes<R: Read + Seek>(
    file: &RawFile,
    r: &mut R,
    dir: &RawIfd,
    tag: u16,
) -> Result<Option<Vec<u8>>, IoError> {
    let Some(len) = pages::metadata_len(file, dir, tag)?.filter(|&len| len > 0) else {
        return Ok(None);
    };
    let Some(entry) = dir.get(tag) else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).map_err(ifd::no_memory)?;
    match file.data_offset(entry)? {
        // Up to four bytes lie in the entry itself.
        None => bytes.extend(entry.value.iter().take(len)),
        Some(offset) => {
            bytes.resize(len, 0);
            r.seek(SeekFrom::Start(offset))?;
            r.read_exact(&mut bytes).map_err(IoError::from_read)?;
        }
    }
    Ok(Some(bytes))
}

/// Pixels per inch. Scanners sometimes write nonsense here (0/0, or random
/// numbers on a thumbnail page), so anything implausible or unreadable is
/// dropped rather than reported as an error.
fn resolution<R: Read + Seek>(file: &RawFile, r: &mut R, dir: &RawIfd) -> Option<f32> {
    let (num, den) = file.rational(r, dir.get(ifd::X_RESOLUTION)?)?;
    if den == 0 {
        return None;
    }
    let unit = dir
        .get(ifd::RESOLUTION_UNIT)
        .and_then(|e| file.scalar(e))
        .unwrap_or(2);
    let per_inch = match unit {
        2 => 1.0,
        3 => 2.54, // stated per centimetre
        _ => return None,
    };
    let dpi = f64::from(num) / f64::from(den) * per_inch;
    (1.0..=100_000.0).contains(&dpi).then_some(dpi as f32)
}
