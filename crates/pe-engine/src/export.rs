//! Export (plan, Task 11): what to write, checked before any work starts,
//! and the profile to write it in.

use crate::{EditDoc, EngineError, Scan};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use pe_color::IccProfile;
use pe_io::limits::{MAX_PIXELS, MAX_SIDE};
use serde::{Deserialize, Serialize};

/// The longest a JPEG's side can be.
const JPEG_MAX_SIDE: u32 = 65_535;
const MAX_PRINT_MM: f32 = 5_000.0;
const MAX_PPI: f32 = 10_000.0;

fn bad(why: impl Into<String>) -> EngineError {
    EngineError::BadExportSize(why.into())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ExportFormat {
    Tiff { sixteen_bit: bool, lzw: bool },
    Jpeg { quality: u8 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ExportSize {
    Original,
    LongEdgePx(u32),
    Print { long_edge_mm: f32, ppi: f32 },
}

/// By value, so presets work on the other computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OutputProfile {
    Source,
    Srgb,
    AdobeRgb,
    ProPhoto,
    DisplayP3,
    GrayGamma22,
    Custom { name: String, icc_base64: String },
}

/// What to export. No personal details: presets store this.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportSpec {
    pub format: ExportFormat,
    pub size: ExportSize,
    pub profile: OutputProfile,
}

/// An export that has passed the one gate for sizes (R2-M3).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedExport {
    pub width: u32,
    pub height: u32,
    pub out_channels: u8,
    /// The one buffer a JPEG is encoded from; `None` for a TIFF, which
    /// streams.
    pub whole_image_bytes: Option<u64>,
}

/// The spec on its own, with no image: what preset loading uses.
pub fn validate_spec(spec: &ExportSpec) -> Result<(), EngineError> {
    match spec.size {
        ExportSize::Original => {}
        ExportSize::LongEdgePx(n) => {
            if !(1..=MAX_SIDE).contains(&n) {
                return Err(bad(format!(
                    "the long edge must be from 1 to {MAX_SIDE} pixels"
                )));
            }
        }
        ExportSize::Print { long_edge_mm, ppi } => {
            if !(long_edge_mm.is_finite() && long_edge_mm > 0.0 && long_edge_mm <= MAX_PRINT_MM) {
                return Err(bad(format!(
                    "the print's long edge must be more than 0 and at most {MAX_PRINT_MM} mm"
                )));
            }
            if !(ppi.is_finite() && ppi > 0.0 && ppi <= MAX_PPI) {
                return Err(bad(format!(
                    "pixels per inch must be more than 0 and at most {MAX_PPI}"
                )));
            }
        }
    }
    if let ExportFormat::Jpeg { quality } = spec.format
        && !(1..=100).contains(&quality)
    {
        return Err(bad("JPEG quality must be from 1 to 100"));
    }
    Ok(())
}

/// The output size for `size` from a `w` × `h` picture.
pub fn output_pixels(size: &ExportSize, w: u32, h: u32) -> Result<(u32, u32), EngineError> {
    if w == 0 || h == 0 {
        return Err(bad("the picture has no pixels"));
    }
    let long = match *size {
        ExportSize::Original => return Ok((w, h)),
        ExportSize::LongEdgePx(n) => f64::from(n),
        ExportSize::Print { long_edge_mm, ppi } => {
            (f64::from(long_edge_mm) / 25.4 * f64::from(ppi)).round()
        }
    };
    let (src_long, src_short) = (f64::from(w.max(h)), f64::from(w.min(h)));
    let short = (src_short * long / src_long).round();
    if !(long.is_finite() && short.is_finite()) || long < 1.0 || short < 1.0 {
        return Err(bad("a side would be less than one pixel"));
    }
    if long > f64::from(MAX_SIDE) {
        return Err(bad(format!("a side would be more than {MAX_SIDE} pixels")));
    }
    let (long, short) = (long as u32, short as u32);
    Ok(if w >= h { (long, short) } else { (short, long) })
}

/// Whether `profile` is a grey one. A custom profile that can't be read is
/// an error.
fn is_gray(profile: &OutputProfile) -> Result<bool, EngineError> {
    Ok(match profile {
        OutputProfile::GrayGamma22 => true,
        OutputProfile::Custom { icc_base64, .. } => custom(icc_base64)?.is_gray(),
        _ => false,
    })
}

fn custom(icc_base64: &str) -> Result<IccProfile, EngineError> {
    let bytes = STANDARD
        .decode(icc_base64.as_bytes())
        .map_err(|_| pe_color::ColorError::BadProfile)?;
    Ok(IccProfile::from_bytes(&bytes)?)
}

/// Everything about an export that can be known before it starts, or why
/// it can't be done. `src_w` × `src_h` is the picture as it will be
/// exported (turned), `src_channels` 1 or 3.
pub fn resolve_export(
    spec: &ExportSpec,
    src_w: u32,
    src_h: u32,
    src_channels: u8,
) -> Result<ResolvedExport, EngineError> {
    validate_spec(spec)?;
    let (width, height) = output_pixels(&spec.size, src_w, src_h)?;
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(bad(format!(
            "that is {} million pixels; the most is {}",
            pixels / 1_000_000,
            MAX_PIXELS / 1_000_000
        )));
    }
    let out_channels = match spec.format {
        ExportFormat::Jpeg { .. } => {
            if width > JPEG_MAX_SIDE || height > JPEG_MAX_SIDE {
                return Err(bad(format!(
                    "a JPEG can be at most {JPEG_MAX_SIDE} pixels on a side"
                )));
            }
            3
        }
        ExportFormat::Tiff { .. } => {
            let gray_profile = match spec.profile {
                OutputProfile::Source => src_channels == 1,
                ref other => is_gray(other)?,
            };
            match (src_channels, gray_profile) {
                (1, true) => 1,
                // A grey scan in a colour profile: neutral colour.
                (1, false) => 3,
                (_, true) => {
                    return Err(bad(
                        "a colour scan can't be written in a greyscale profile yet",
                    ));
                }
                (_, false) => 3,
            }
        }
    };
    let whole_image_bytes =
        matches!(spec.format, ExportFormat::Jpeg { .. }).then(|| pixels * u64::from(out_channels));
    Ok(ResolvedExport {
        width,
        height,
        out_channels,
        whole_image_bytes,
    })
}

/// The profile the exported file is written in.
pub fn resolve_output_profile(
    spec: &ExportSpec,
    scan: &Scan,
    doc: &EditDoc,
) -> Result<IccProfile, EngineError> {
    let gray = scan.level0.channels == 1;
    if let ExportFormat::Jpeg { .. } = spec.format {
        return Ok(IccProfile::srgb());
    }
    let profile = match &spec.profile {
        OutputProfile::Source => match &scan.meta.icc {
            Some(bytes) => IccProfile::from_bytes(bytes)?,
            None if gray => IccProfile::gray_gamma22(),
            None => IccProfile::adobe_rgb(),
        },
        OutputProfile::Srgb => IccProfile::srgb(),
        OutputProfile::AdobeRgb => IccProfile::adobe_rgb(),
        OutputProfile::ProPhoto => IccProfile::prophoto(),
        OutputProfile::DisplayP3 => IccProfile::display_p3(),
        OutputProfile::GrayGamma22 => IccProfile::gray_gamma22(),
        OutputProfile::Custom { icc_base64, .. } => custom(icc_base64)?,
    };
    let _ = doc;
    if !gray && profile.is_gray() {
        return Err(bad(
            "a colour scan can't be written in a greyscale profile yet",
        ));
    }
    Ok(profile)
}
