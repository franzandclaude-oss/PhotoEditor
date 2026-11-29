//! The edit document: everything the user has decided about one photo. It
//! is what undo steps through and what the sidecar stores.
//!
//! The stored form is read back by later versions of the program and on the
//! other computer, so it only ever grows: a field that is missing takes its
//! default, and a field this version does not know is ignored. Names of
//! fields and variants are part of the file format.

use crate::convert::Conversion;
use crate::geometry::Geometry;
use crate::tone::Tone;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What kind of scan the file holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScanType {
    /// A finished positive image, ready to look at.
    #[default]
    DevelopedPositive,
    /// Linear scanner data of a negative, not yet inverted.
    RawNegative,
    /// Linear scanner data of a positive.
    RawPositive,
}

/// The film that was scanned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilmKind {
    #[default]
    ColourNegative,
    BwNegative,
    Slide,
}

/// What the photo was shot and scanned as.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilmSetup {
    pub scan_type: ScanType,
    pub film: FilmKind,
    /// The film was soaked ("souped") before development.
    pub souped: bool,
    /// The film was redscaled. Added in format 4 of the edits file.
    pub redscale: bool,
    /// The film was cross-processed. Added in format 4 of the edits file.
    pub cross_processed: bool,
}

impl FilmSetup {
    /// Souped, redscaled or cross-processed: the film's colour is meant.
    /// No alignment by Auto on open; a notice says why.
    pub fn colour_intended(&self) -> bool {
        self.souped || self.redscale || self.cross_processed
    }
}

/// Which colour profile the scan's samples are read with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputProfileChoice {
    /// The embedded profile, or a standard one that suits the scan.
    #[default]
    Auto,
    Srgb,
    AdobeRgb,
    GrayGamma22,
    LinearAdobeRgb,
    /// A profile the user picked from a file: stored by value so the sidecar
    /// works on the other computer.
    ///
    /// The profile is shared, not copied, when a document is cloned: every
    /// undo step and version holding the same profile holds one copy of it.
    /// Stored in the file as an ordinary string.
    Custom {
        name: String,
        icc_base64: Arc<str>,
    },
}

/// Every edit made to one photo.
///
/// Not `Eq`: the tone settings are numbers with a fraction (R-C15).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditDoc {
    pub film: FilmSetup,
    pub input_profile: InputProfileChoice,
    pub geometry: Geometry,
    /// Added in format 3 of the edits file; earlier files have the default.
    pub tone: Tone,
    /// The negative conversion; `None` until it has been worked out. Added
    /// in format 4 of the edits file; earlier files have none.
    pub conversion: Option<Conversion>,
}

impl EditDoc {
    /// Whether this is a raw negative: the scan's values are the scanner's
    /// own, and the conversion (when set and on) makes the positive. The
    /// input profile has no effect on a raw negative.
    pub fn is_raw_negative(&self) -> bool {
        self.film.scan_type == ScanType::RawNegative
    }

    /// Whether `other` sends the same picture into Levels as this one, so
    /// the histogram of what goes into Levels is the same for both: the
    /// same film setup, input profile, conversion, trim and balance. Levels, Curves,
    /// saturation, black-and-white and toning come after it, and a turn
    /// doesn't change what is counted, so none of them matter.
    pub fn same_levels_input(&self, other: &EditDoc) -> bool {
        self.film == other.film
            && self.input_profile == other.input_profile
            && self.conversion == other.conversion
            && self.geometry.trim == other.geometry.trim
            && self.tone.balance == other.tone.balance
    }

    /// Whether `other` sends the same picture into Curves as this one: the
    /// same as [`EditDoc::same_levels_input`] and the same Levels, which
    /// come just before Curves. Curves, saturation, black-and-white and
    /// toning come after it, and a turn doesn't change what is counted.
    pub fn same_curves_input(&self, other: &EditDoc) -> bool {
        self.same_levels_input(other) && self.tone.levels == other.tone.levels
    }
}
