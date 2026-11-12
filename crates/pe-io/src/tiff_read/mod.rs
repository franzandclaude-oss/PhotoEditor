//! Opening a TIFF file: structure, page roles and metadata.
//!
//! Opening is done in two passes. The first (`ifd`, `pages`) reads the raw
//! directories itself and checks every size the file declares against the
//! limits and the file's real length. Only a file that passes is handed to
//! the `tiff` crate, which then reads the metadata values.

mod ifd;
mod pages;

pub use pages::{Channels, Compression, PageInfo, PageRole, SampleDepth};

use crate::limits::MAX_TAG_BYTES;
use crate::{IoError, SilverFastInfo, parse_silverfast_xmp};
use ifd::RawFile;
use pages::StripLayout;
use std::fmt;
use std::io::{Read, Seek, SeekFrom};
use tiff::decoder::ifd::Value;
use tiff::decoder::{Decoder, IfdDecoder, Limits};
use tiff::tags::{IfdPointer, Tag};

/// Never let the `tiff` crate build a decode buffer larger than this.
const MAX_DECODE_BUFFER: u64 = 1 << 30;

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
    /// Owns the reader. Pixel reading seeks on it through `inner()`.
    #[allow(dead_code)]
    decoder: Decoder<R>,
    pages: Vec<PageInfo>,
    /// Checked strip positions per page, for pixel reading; `None` for a
    /// page that cannot be read.
    #[allow(dead_code)]
    layouts: Vec<Option<StripLayout>>,
    meta: ScanMeta,
    image: usize,
    infrared: Option<usize>,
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
        let lengths = MetaLengths {
            icc: pages::metadata_len(&file, image_dir, ifd::ICC_PROFILE)?,
            xmp: pages::metadata_len(&file, image_dir, ifd::XMP)?,
            software: pages::metadata_len(&file, image_dir, ifd::SOFTWARE)?,
        };

        // The file's claims have been checked; the library may see it now.
        // It starts reading wherever the reader happens to be.
        reader.seek(SeekFrom::Start(0))?;
        let mut limits = Limits::default();
        limits.ifd_value_size = MAX_TAG_BYTES;
        limits.decoding_buffer_size =
            usize::try_from(classified.largest_strip.min(MAX_DECODE_BUFFER)).unwrap_or(usize::MAX);
        let mut decoder = Decoder::new(reader)
            .map_err(IoError::from_tiff)?
            .with_limits(limits);
        let meta = read_meta(&mut decoder, image_dir.offset, &lengths)?;

        Ok(TiffSource {
            decoder,
            pages: classified.pages,
            layouts: classified.layouts,
            meta,
            image: classified.image,
            infrared: classified.infrared,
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

/// Validated byte lengths of the image page's metadata tags.
struct MetaLengths {
    icc: Option<usize>,
    xmp: Option<usize>,
    software: Option<usize>,
}

fn read_meta<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    image_ifd: u64,
    lengths: &MetaLengths,
) -> Result<ScanMeta, IoError> {
    let directory = decoder
        .read_directory(IfdPointer(image_ifd))
        .map_err(IoError::from_tiff)?;
    let mut tags = decoder.read_directory_tags(&directory);

    let icc = tag_bytes(&mut tags, Tag::IccProfile, lengths.icc)?;
    let xmp = tag_bytes(&mut tags, Tag::from_u16_exhaustive(ifd::XMP), lengths.xmp)?.map(|bytes| {
        match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
        }
    });
    let software = tag_bytes(&mut tags, Tag::Software, lengths.software)?.and_then(|bytes| {
        let text = bytes.split(|&b| b == 0).next().unwrap_or_default();
        let text = String::from_utf8_lossy(text).trim().to_string();
        (!text.is_empty()).then_some(text)
    });
    let silverfast = xmp.as_deref().and_then(parse_silverfast_xmp);
    let dpi = resolution(&mut tags);

    Ok(ScanMeta {
        icc,
        xmp,
        silverfast,
        dpi,
        software,
    })
}

/// The bytes of a tag whose length was validated in the first pass. They
/// are read straight into one buffer of that length.
fn tag_bytes(
    tags: &mut IfdDecoder<'_>,
    tag: Tag,
    len: Option<usize>,
) -> Result<Option<Vec<u8>>, IoError> {
    let Some(len) = len.filter(|&len| len > 0) else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).map_err(ifd::no_memory)?;
    bytes.resize(len, 0);
    match tags
        .find_tag_bytes(tag, &mut bytes, 0)
        .map_err(IoError::from_tiff)?
    {
        Some(read) if read == len => Ok(Some(bytes)),
        _ => Err(IoError::Truncated),
    }
}

/// Pixels per inch. Scanners sometimes write nonsense here (0/0, or random
/// numbers on a thumbnail page), so anything implausible is dropped rather
/// than reported as an error.
fn resolution(tags: &mut IfdDecoder<'_>) -> Option<f32> {
    let (num, den) = match tags.find_tag(Tag::XResolution).ok()?? {
        Value::Rational(num, den) => (num, den),
        _ => return None,
    };
    if den == 0 {
        return None;
    }
    let unit = tags
        .find_tag(Tag::ResolutionUnit)
        .ok()
        .flatten()
        .and_then(|v| v.into_u16().ok())
        .unwrap_or(2);
    let per_inch = match unit {
        2 => 1.0,
        3 => 2.54, // stated per centimetre
        _ => return None,
    };
    let dpi = f64::from(num) / f64::from(den) * per_inch;
    (1.0..=100_000.0).contains(&dpi).then_some(dpi as f32)
}
