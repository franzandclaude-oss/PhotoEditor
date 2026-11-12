//! What each page of a file is (format and role), and the checks that make
//! its strips safe to read.

use super::ifd::{self, RawFile, RawIfd};
use crate::IoError;
use crate::limits::{MAX_LZW_EXPANSION, MAX_LZW_STRIP_BYTES, MAX_PIXELS, MAX_SIDE, MAX_TAG_BYTES};
use std::cell::RefCell;
use std::io::{Read, Seek};

/// Bits per sample of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleDepth {
    U8,
    U16,
}

impl SampleDepth {
    pub(super) fn bytes(self) -> u64 {
        match self {
            SampleDepth::U8 => 1,
            SampleDepth::U16 => 2,
        }
    }
}

/// Channel layout of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channels {
    Gray,
    Rgb,
}

impl Channels {
    pub(super) fn count(self) -> u64 {
        match self {
            Channels::Gray => 1,
            Channels::Rgb => 3,
        }
    }
}

/// How a page's strips are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    None,
    /// LZW; `predictor2` is true when rows were horizontally differenced
    /// before compression (TIFF predictor 2).
    Lzw {
        predictor2: bool,
    },
}

/// What a page is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRole {
    /// The photograph: the page with the most pixels.
    Image,
    /// Any other page, such as a preview. It may be in a format that cannot
    /// be read; such a page is listed but never decoded.
    Thumbnail,
    /// The scanner's infrared channel for the image page.
    Infrared,
}

/// One page of a file.
///
/// For a `Thumbnail` page in a format that cannot be read, `depth`,
/// `channels` and `compression` are only the nearest description.
#[derive(Debug, Clone, PartialEq)]
pub struct PageInfo {
    /// Position of the page in the file, from 0.
    pub index: usize,
    pub width: u32,
    pub height: u32,
    pub depth: SampleDepth,
    pub channels: Channels,
    pub compression: Compression,
    pub role: PageRole,
}

/// Where the strips of a readable page lie. Every strip has been checked to
/// lie inside the file and to be able to hold its rows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StripLayout {
    /// Rows in every strip but the last, never more than the page's height.
    pub rows_per_strip: u32,
    pub offsets: Vec<u32>,
    pub byte_counts: Vec<u32>,
}

/// The pages of a file with their roles.
#[derive(Debug)]
pub(crate) struct Classified {
    pub pages: Vec<PageInfo>,
    /// Strip layout per page; `None` for a page that cannot be read.
    pub layouts: Vec<Option<StripLayout>>,
    /// Index of the `Image` page.
    pub image: usize,
    /// Index of the first `Infrared` page.
    pub infrared: Option<usize>,
}

/// A page as its directory describes it, before any role is known.
struct Described {
    width: u32,
    height: u32,
    depth: SampleDepth,
    channels: Channels,
    compression: Compression,
    /// Why the page cannot be read, if it cannot.
    problem: Option<IoError>,
}

impl Described {
    fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    fn row_bytes(&self) -> u64 {
        // At most 2^32 × 3 × 2.
        u64::from(self.width) * self.channels.count() * self.depth.bytes()
    }
}

fn unsupported(found: impl Into<String>) -> IoError {
    IoError::Unsupported {
        found: found.into(),
    }
}

/// The value of a tag that must hold one number; `None` when the directory
/// does not have the tag. A tag that is there but is not a single BYTE,
/// SHORT or LONG is an error, never the tag's default: guessing what it
/// meant would read the pixels the wrong way. `what` names it in plain words.
fn single(file: &RawFile, dir: &RawIfd, tag: u16, what: &str) -> Result<Option<u32>, IoError> {
    match dir.get(tag) {
        None => Ok(None),
        Some(entry) => match file.scalar(entry) {
            Some(value) => Ok(Some(value)),
            None => Err(unsupported(format!("{what} that cannot be understood"))),
        },
    }
}

fn describe<R: Read + Seek>(file: &RawFile, r: &mut R, dir: &RawIfd) -> Described {
    let scalar = |tag: u16| dir.get(tag).and_then(|e| file.scalar(e));
    // The first problem met is the one reported.
    let problem: RefCell<Option<IoError>> = RefCell::new(None);
    let flag = |err: IoError| {
        problem.borrow_mut().get_or_insert(err);
    };
    // A malformed tag is flagged; the page is then described as if the tag
    // were missing, but it will not be read.
    let number = |tag: u16, what: &str| -> Option<u32> {
        single(file, dir, tag, what).unwrap_or_else(|err| {
            flag(err);
            None
        })
    };

    if [
        ifd::TILE_WIDTH,
        ifd::TILE_LENGTH,
        ifd::TILE_OFFSETS,
        ifd::TILE_BYTE_COUNTS,
    ]
    .iter()
    .any(|&tag| dir.has(tag))
    {
        flag(unsupported("a tiled layout"));
    }

    let samples = number(ifd::SAMPLES_PER_PIXEL, "a channel count").unwrap_or(1);
    let (channels, expected) = match number(ifd::PHOTOMETRIC, "a colour type") {
        Some(1) => (Channels::Gray, 1),
        Some(2) => (Channels::Rgb, 3),
        other => {
            flag(unsupported(match other {
                None => "a page that does not say what its colours are".to_string(),
                Some(0) => "inverted greyscale (WhiteIsZero)".to_string(),
                Some(3) => "palette (indexed) colour".to_string(),
                Some(4) => "a transparency mask".to_string(),
                Some(5) => "CMYK colour".to_string(),
                Some(6) => "YCbCr colour".to_string(),
                Some(8..=10) => "CIE L*a*b* colour".to_string(),
                Some(n) => format!("colour type {n}"),
            }));
            let nearest = if samples >= 3 {
                Channels::Rgb
            } else {
                Channels::Gray
            };
            (nearest, samples)
        }
    };
    if samples > expected || dir.has(ifd::EXTRA_SAMPLES) {
        flag(unsupported("extra channels (alpha)"));
    } else if samples < expected {
        flag(unsupported(format!(
            "a colour page with {samples} channel(s)"
        )));
    }

    // A few values at most: anything longer is not a list of channels.
    let mut short_list = |tag: u16, default: u32| -> Vec<u32> {
        match dir.get(tag) {
            None => vec![default],
            Some(entry) if entry.count == 0 || entry.count > 8 => {
                flag(unsupported(format!("{} channels", entry.count)));
                vec![default]
            }
            Some(entry) => file.unsigned_list(r, entry).unwrap_or_else(|err| {
                flag(err);
                vec![default]
            }),
        }
    };
    let bits = short_list(ifd::BITS_PER_SAMPLE, 1);
    let formats = short_list(ifd::SAMPLE_FORMAT, 1);

    let depth = if bits.iter().any(|&b| b != bits[0]) {
        flag(unsupported("channels of different bit depths"));
        SampleDepth::U8
    } else {
        match bits[0] {
            8 => SampleDepth::U8,
            16 => SampleDepth::U16,
            n => {
                flag(unsupported(format!("{n}-bit samples")));
                SampleDepth::U8
            }
        }
    };
    if let Some(&format) = formats.iter().find(|&&f| f != 1) {
        flag(unsupported(match format {
            2 => "signed samples".to_string(),
            3 => "floating-point samples".to_string(),
            n => format!("sample format {n}"),
        }));
    }

    let predictor = number(ifd::PREDICTOR, "a predictor setting").unwrap_or(1);
    let compression = match number(ifd::COMPRESSION, "a compression setting").unwrap_or(1) {
        1 => Compression::None,
        5 => Compression::Lzw {
            predictor2: predictor == 2,
        },
        other => {
            flag(unsupported(match other {
                2..=4 => "fax (CCITT) compression".to_string(),
                6 | 7 => "JPEG compression".to_string(),
                8 | 32946 => "ZIP (Deflate) compression".to_string(),
                32773 => "PackBits compression".to_string(),
                n => format!("compression type {n}"),
            }));
            Compression::None
        }
    };
    match (compression, predictor) {
        (_, 1) | (Compression::Lzw { .. }, 2) => {}
        (_, 3) => flag(unsupported("a floating-point predictor")),
        (Compression::None, 2) => flag(unsupported("a predictor without compression")),
        (_, n) => flag(unsupported(format!("predictor {n}"))),
    }

    let planar = number(ifd::PLANAR_CONFIGURATION, "a colour-plane setting").unwrap_or(1);
    if samples > 1 {
        match planar {
            1 => {}
            2 => flag(unsupported("separate colour planes")),
            n => flag(unsupported(format!("colour-plane layout {n}"))),
        }
    }

    match number(ifd::FILL_ORDER, "a bit order setting").unwrap_or(1) {
        1 => {}
        2 => flag(unsupported("a reversed bit order")),
        n => flag(unsupported(format!("bit order {n}"))),
    }

    Described {
        width: scalar(ifd::IMAGE_WIDTH).unwrap_or(0),
        height: scalar(ifd::IMAGE_LENGTH).unwrap_or(0),
        depth,
        channels,
        compression,
        problem: problem.into_inner(),
    }
}

/// The size limits of a page that is going to be read.
fn check_size(page: &Described) -> Result<(), IoError> {
    let (w, h) = (page.width, page.height);
    if w == 0 || h == 0 {
        return Err(IoError::Read("an image in it has no pixels".to_string()));
    }
    if w > MAX_SIDE || h > MAX_SIDE || page.pixels() > MAX_PIXELS {
        return Err(IoError::TooLarge(format!("{w} × {h} pixels")));
    }
    Ok(())
}

/// Checks the strips of a page whose format and size are already accepted.
/// Only once the tables are known to have the right length, and to lie
/// inside the file, are they read.
fn strips<R: Read + Seek>(
    file: &RawFile,
    r: &mut R,
    dir: &RawIfd,
    page: &Described,
) -> Result<StripLayout, IoError> {
    // Without the tag, the page is one strip.
    let rows_per_strip = single(file, dir, ifd::ROWS_PER_STRIP, "a rows-per-strip setting")?
        .unwrap_or(u32::MAX)
        .min(page.height);
    if rows_per_strip == 0 {
        return Err(IoError::Truncated);
    }
    let expected = page.height.div_ceil(rows_per_strip);
    let offsets = dir.get(ifd::STRIP_OFFSETS).ok_or(IoError::Truncated)?;
    let byte_counts = dir.get(ifd::STRIP_BYTE_COUNTS).ok_or(IoError::Truncated)?;
    if offsets.count != expected || byte_counts.count != expected {
        return Err(IoError::Truncated);
    }
    let offsets = file.unsigned_list(r, offsets)?;
    let byte_counts = file.unsigned_list(r, byte_counts)?;

    let row_bytes = page.row_bytes();
    let mut rows_left = u64::from(page.height);
    for (&offset, &byte_count) in offsets.iter().zip(&byte_counts) {
        let rows = rows_left.min(u64::from(rows_per_strip));
        rows_left -= rows;
        let byte_count = u64::from(byte_count);
        if u64::from(offset) + byte_count > file.len {
            return Err(IoError::Truncated);
        }
        // At most 100,000 rows of 600,000 bytes.
        let decoded = rows * row_bytes;
        let enough = match page.compression {
            Compression::None => byte_count >= decoded,
            Compression::Lzw { .. } => decoded <= byte_count.saturating_mul(MAX_LZW_EXPANSION),
        };
        if !enough {
            return Err(IoError::Truncated);
        }
        // An LZW strip is decoded whole, so its size is limited too.
        if matches!(page.compression, Compression::Lzw { .. }) && decoded > MAX_LZW_STRIP_BYTES {
            return Err(IoError::TooLarge(format!(
                "one compressed piece of it unpacks to {} MB",
                decoded >> 20
            )));
        }
    }
    Ok(StripLayout {
        rows_per_strip,
        offsets,
        byte_counts,
    })
}

/// Describes every page, gives each its role and validates what will be read.
///
/// The page with the most pixels is the `Image` (the first wins a tie); it
/// must be readable, or the file is refused. A 16-bit grey page of exactly
/// its size, next to a colour image, is `Infrared` and must pass the same
/// checks. Every other page is a `Thumbnail`, and one that fails the checks
/// is kept in the list without a layout.
pub(crate) fn classify<R: Read + Seek>(file: &RawFile, r: &mut R) -> Result<Classified, IoError> {
    let mut described: Vec<Described> =
        file.ifds.iter().map(|dir| describe(file, r, dir)).collect();

    let mut image = 0;
    for (index, page) in described.iter().enumerate() {
        if page.pixels() > described[image].pixels() {
            image = index;
        }
    }
    if let Some(problem) = described[image].problem.take() {
        return Err(problem);
    }
    check_size(&described[image])?;
    let (image_width, image_height, image_channels) = {
        let page = &described[image];
        (page.width, page.height, page.channels)
    };

    let mut pages = Vec::with_capacity(described.len());
    let mut layouts = Vec::with_capacity(described.len());
    let mut infrared = None;
    for (index, (page, dir)) in described.iter().zip(&file.ifds).enumerate() {
        let is_infrared = index != image
            && page.problem.is_none()
            && image_channels == Channels::Rgb
            && page.channels == Channels::Gray
            && page.depth == SampleDepth::U16
            && (page.width, page.height) == (image_width, image_height);
        let (role, layout) = if index == image {
            (PageRole::Image, Some(strips(file, r, dir, page)?))
        } else if is_infrared {
            infrared.get_or_insert(index);
            (PageRole::Infrared, Some(strips(file, r, dir, page)?))
        } else {
            let readable = page.problem.is_none() && check_size(page).is_ok();
            let layout = if readable {
                strips(file, r, dir, page).ok()
            } else {
                None
            };
            (PageRole::Thumbnail, layout)
        };
        pages.push(PageInfo {
            index,
            width: page.width,
            height: page.height,
            depth: page.depth,
            channels: page.channels,
            compression: page.compression,
            role,
        });
        layouts.push(layout);
    }
    Ok(Classified {
        pages,
        layouts,
        image,
        infrared,
    })
}

/// The validated length in bytes of a metadata tag made of bytes (profile,
/// XMP packet, text). `None` when the tag is absent or holds something else.
pub(crate) fn metadata_len(
    file: &RawFile,
    dir: &RawIfd,
    tag: u16,
) -> Result<Option<usize>, IoError> {
    let Some(entry) = dir.get(tag).filter(|e| e.is_bytes()) else {
        return Ok(None);
    };
    let len = usize::try_from(entry.count).unwrap_or(usize::MAX);
    if len > MAX_TAG_BYTES {
        return Err(IoError::TooLarge(format!(
            "it holds a block of information of {} MB",
            len >> 20
        )));
    }
    file.data_offset(entry)?;
    Ok(Some(len))
}
