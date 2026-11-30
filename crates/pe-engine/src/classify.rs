//! A first guess at the film setup, from what the scanner software wrote
//! into the file.

use crate::doc::{FilmKind, FilmSetup, ScanType};
use pe_io::{Channels, ScanMeta};

/// Whether the file carries SilverFast's raw negative markers: `Negative=Yes`
/// and `Gamma=1`. The classifier calls a scan a raw negative on these and
/// nothing else; a scan the user marks "Raw negative" by hand may lack them
/// (stage 3, decision 201).
pub fn has_raw_negative_markers(meta: &ScanMeta) -> bool {
    let info = meta.silverfast.as_ref();
    info.and_then(|info| info.negative) == Some(true)
        && info.and_then(|info| info.gamma) == Some(1.0)
}

/// Whether the scan's own markers say its numbers are linear scanner data
/// (decision 201, the reviewer's Q6): the raw negative markers, or
/// SilverFast's `Gamma=1` with its HDR scan mark (a raw positive). A scan
/// marked "Raw negative" by hand that this recognises gets no warning about
/// non-linear data, even when `Negative=No`: it is not marked negative, but
/// it is recognised as linear RAW. [`has_raw_negative_markers`] stays the
/// classifier's own rule and is not weakened.
pub fn is_recognised_linear_raw(meta: &ScanMeta) -> bool {
    let info = meta.silverfast.as_ref();
    has_raw_negative_markers(meta)
        || (info.and_then(|info| info.gamma) == Some(1.0)
            && info.and_then(|info| info.hdr_scan) == Some(true))
}

/// The film setup a newly opened scan starts with.
///
/// The scan type comes from the file alone. `folder_default` is the setup
/// the user last chose for this folder: it supplies the three colour ticks, and the film
/// when the scan itself does not settle it.
pub fn classify(
    meta: &ScanMeta,
    channels: Channels,
    folder_default: Option<&FilmSetup>,
) -> FilmSetup {
    let info = meta.silverfast.as_ref();
    let negative = info.and_then(|info| info.negative) == Some(true);
    let linear = info.and_then(|info| info.gamma) == Some(1.0);
    let hdr = info.and_then(|info| info.hdr_scan) == Some(true);

    let scan_type = if negative && linear {
        ScanType::RawNegative
    } else if linear && hdr {
        ScanType::RawPositive
    } else {
        ScanType::DevelopedPositive
    };

    let negative_film = match channels {
        Channels::Rgb => FilmKind::ColourNegative,
        Channels::Gray => FilmKind::BwNegative,
    };
    let film = match scan_type {
        ScanType::RawNegative => negative_film,
        ScanType::RawPositive => FilmKind::Slide,
        ScanType::DevelopedPositive => folder_default.map_or(negative_film, |setup| setup.film),
    };

    FilmSetup {
        scan_type,
        film,
        souped: folder_default.is_some_and(|setup| setup.souped),
        redscale: folder_default.is_some_and(|setup| setup.redscale),
        cross_processed: folder_default.is_some_and(|setup| setup.cross_processed),
    }
}
