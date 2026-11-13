//! Which colour profile a scan's samples are read with.

use crate::doc::{EditDoc, InputProfileChoice, ScanType};
use crate::error::EngineError;
use crate::raster::ch_of;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use pe_color::{ColorError, IccProfile, ToWorking};
use pe_io::{Channels, ScanMeta};

/// Something the user should be told about how a scan is being shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The file has no colour profile; sRGB is assumed.
    AssumedSrgb,
    /// The file has no colour profile; grey with gamma 2.2 is assumed.
    AssumedGrayGamma22,
    /// A raw positive with no colour profile; linear data is assumed (Adobe
    /// RGB primaries for colour, plain linear grey for a grey scan).
    AssumedLinearAdobeRgb,
    /// A raw negative, shown as the scanner recorded it: not yet inverted.
    RawNegativeNotConverted,
}

/// The profile the scan's samples are read with, and what to tell the user
/// when it had to be assumed.
///
/// With [`InputProfileChoice::Auto`] the embedded profile is used when the
/// file has one; otherwise a standard profile is assumed from the scan type
/// in `doc`, with a notice. Any other choice is used as it is.
///
/// A profile that cannot be read, or that is not of the scan's kind (an RGB
/// profile for a grey scan or the reverse), is an error; this includes the
/// embedded one. Nothing is swapped in silently.
pub fn resolve_input_profile(
    meta: &ScanMeta,
    channels: Channels,
    doc: &EditDoc,
) -> Result<(IccProfile, Option<Notice>), EngineError> {
    let gray = channels == Channels::Gray;
    let linear = || {
        if gray {
            IccProfile::linear_gray()
        } else {
            IccProfile::linear_adobe_rgb()
        }
    };

    let (profile, notice) = match &doc.input_profile {
        InputProfileChoice::Auto => match (&meta.icc, doc.film.scan_type) {
            (Some(bytes), _) => (IccProfile::from_bytes(bytes)?, None),
            (None, ScanType::RawNegative) => (linear(), Some(Notice::RawNegativeNotConverted)),
            (None, ScanType::RawPositive) => (linear(), Some(Notice::AssumedLinearAdobeRgb)),
            (None, ScanType::DevelopedPositive) if gray => {
                (IccProfile::gray_gamma22(), Some(Notice::AssumedGrayGamma22))
            }
            (None, ScanType::DevelopedPositive) => (IccProfile::srgb(), Some(Notice::AssumedSrgb)),
        },
        InputProfileChoice::Srgb => (IccProfile::srgb(), None),
        InputProfileChoice::AdobeRgb => (IccProfile::adobe_rgb(), None),
        InputProfileChoice::GrayGamma22 => (IccProfile::gray_gamma22(), None),
        InputProfileChoice::LinearAdobeRgb => (IccProfile::linear_adobe_rgb(), None),
        InputProfileChoice::Custom { icc_base64, .. } => {
            let bytes = STANDARD
                .decode(icc_base64.as_bytes())
                .map_err(|_| ColorError::BadProfile)?;
            (IccProfile::from_bytes(&bytes)?, None)
        }
    };

    // Building the conversion is the full check: it refuses a profile of
    // the wrong kind (RGB for a grey scan, the reverse, or neither, such as
    // CMYK) and one that cannot be used as a source at all.
    ToWorking::new(&profile, ch_of(channels))?;
    Ok((profile, notice))
}
