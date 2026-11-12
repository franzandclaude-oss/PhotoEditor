//! Writing a JPEG: always RGB, 8 bits, with the colour profile and the
//! photo's details inside it.

use crate::IoError;
use crate::meta::{ExportMeta, build_xmp, set};
use jpeg_encoder::{ColorType, Encoder, EncodingError, PixelDensity};
use std::io::{BufWriter, Write};

/// The label that marks an APP1 segment as XMP.
const XMP_LABEL: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
/// The longest text put in an Exif field, in bytes. Far more than a camera
/// name or a copyright line needs; it keeps the block inside one segment.
const MAX_EXIF_TEXT: usize = 2000;

pub struct JpegWriteOpts {
    pub width: u32,
    pub height: u32,
    /// 1 (smallest file) to 100 (best picture).
    pub quality: u8,
    /// The profile the pixels are in. Empty: none is written.
    pub icc: Vec<u8>,
    /// Pixels per inch, for programs that print or lay out at a real size.
    pub ppi: Option<f32>,
    /// Details to record. `None` or empty: none are written.
    pub meta: Option<ExportMeta>,
}

fn not_written(err: EncodingError) -> IoError {
    match err {
        EncodingError::IoError(err) => IoError::Os(err),
        other => IoError::Write(other.to_string()),
    }
}

/// `text` cut to at most `max` bytes without splitting a character.
fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A minimal Exif block (a little-endian TIFF with one directory) holding
/// the camera as `Model` and the copyright, so that they show in the file
/// properties of the operating system. `None` if neither is set.
fn build_exif(meta: &ExportMeta) -> Option<Vec<u8>> {
    const MODEL: u16 = 0x0110;
    const COPYRIGHT: u16 = 0x8298;
    const ASCII: u16 = 2;

    // In tag order, as TIFF requires.
    let fields: Vec<(u16, Vec<u8>)> = [(MODEL, &meta.camera), (COPYRIGHT, &meta.copyright)]
        .into_iter()
        .filter_map(|(tag, field)| {
            let text = cut(set(field)?, MAX_EXIF_TEXT);
            // A NUL would end the text early for a reader.
            let mut bytes: Vec<u8> = text.bytes().filter(|&b| b != 0).collect();
            bytes.push(0);
            Some((tag, bytes))
        })
        .collect();
    if fields.is_empty() {
        return None;
    }

    // Header (8), entry count (2), entries (12 each), next directory (4),
    // then the texts too long to sit inside their entries.
    let mut next_text = 8 + 2 + 12 * fields.len() + 4;
    let mut exif = Vec::new();
    let mut texts = Vec::new();
    exif.extend_from_slice(b"II*\0");
    exif.extend_from_slice(&8u32.to_le_bytes());
    exif.extend_from_slice(&(fields.len() as u16).to_le_bytes());
    for (tag, bytes) in &fields {
        exif.extend_from_slice(&tag.to_le_bytes());
        exif.extend_from_slice(&ASCII.to_le_bytes());
        // At most MAX_EXIF_TEXT + 1, so these fit.
        exif.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        if bytes.len() <= 4 {
            let mut inline = [0u8; 4];
            inline[..bytes.len()].copy_from_slice(bytes);
            exif.extend_from_slice(&inline);
        } else {
            exif.extend_from_slice(&(next_text as u32).to_le_bytes());
            texts.extend_from_slice(bytes);
            // Values start on even offsets.
            if bytes.len() % 2 == 1 {
                texts.push(0);
            }
            next_text = 8 + 2 + 12 * fields.len() + 4 + texts.len();
        }
    }
    exif.extend_from_slice(&0u32.to_le_bytes());
    exif.extend_from_slice(&texts);
    Some(exif)
}

/// Writes `rgb8` (`width` × `height` pixels, three bytes each, row by row)
/// as a JPEG to `out`: a file, or a `Vec<u8>` for previews and thumbnails.
///
/// Grey photos are given as RGB by the caller. Nothing is written if the
/// sizes do not fit a JPEG or do not match the pixels.
pub fn write_jpeg<W: Write>(out: W, opts: JpegWriteOpts, rgb8: &[u8]) -> Result<(), IoError> {
    let JpegWriteOpts {
        width,
        height,
        quality,
        icc,
        ppi,
        meta,
    } = opts;
    let (Ok(w), Ok(h)) = (u16::try_from(width), u16::try_from(height)) else {
        return Err(IoError::TooLarge(format!(
            "{width} × {height} pixels; a JPEG holds at most 65,535 on a side"
        )));
    };
    let needed = usize::from(w) * usize::from(h) * 3;
    if needed == 0 || rgb8.len() != needed {
        return Err(IoError::Write(format!(
            "{} bytes of picture for {width} × {height} pixels",
            rgb8.len()
        )));
    }

    let mut out = BufWriter::new(out);
    let mut encoder = Encoder::new(&mut out, quality.clamp(1, 100));
    if let Some(ppi) = ppi.filter(|p| p.is_finite() && (1.0..=65535.0).contains(&p.round())) {
        // In range, so it fits.
        encoder.set_density(PixelDensity::dpi(ppi.round() as u16));
    }
    if let Some(meta) = meta.filter(|m| !m.is_empty()) {
        if let Some(exif) = build_exif(&meta) {
            encoder.add_exif_metadata(&exif).map_err(not_written)?;
        }
        let mut xmp = XMP_LABEL.to_vec();
        xmp.extend_from_slice(build_xmp(&meta).as_bytes());
        encoder.add_app_segment(1, xmp).map_err(not_written)?;
    }
    if !icc.is_empty() {
        encoder.add_icc_profile(&icc).map_err(not_written)?;
    }
    encoder
        .encode(rgb8, w, h, ColorType::Rgb)
        .map_err(not_written)?;
    out.flush()?;
    Ok(())
}
