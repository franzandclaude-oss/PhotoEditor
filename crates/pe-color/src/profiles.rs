//! ICC profiles as plain data.

use std::sync::{Arc, OnceLock};

use lcms2::{ColorSpaceSignature, InfoType, Locale, Profile, ThreadContext};

use crate::ColorError;

/// What kind of pixel data a profile describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Space {
    Gray,
    Rgb,
    Other,
}

/// Plain data: bytes plus facts read once. Holds no lcms handle, so it is
/// `Send + Sync + Clone`.
#[derive(Clone, Debug, PartialEq)]
pub struct IccProfile {
    bytes: Arc<[u8]>,
    description: String,
    space: Space,
    hash: u64,
}

impl IccProfile {
    /// Checks that `bytes` are a readable ICC profile and notes its facts.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ColorError> {
        let context = ThreadContext::new();
        let profile =
            Profile::new_icc_context(&context, bytes).map_err(|_| ColorError::BadProfile)?;
        let description = profile
            .info(InfoType::Description, Locale::new("en_US"))
            .or_else(|| profile.info(InfoType::Description, Locale::none()))
            .unwrap_or_default();
        let space = match profile.color_space() {
            ColorSpaceSignature::GrayData => Space::Gray,
            ColorSpaceSignature::RgbData => Space::Rgb,
            _ => Space::Other,
        };
        Ok(Self {
            bytes: Arc::from(bytes),
            description,
            space,
            hash: fnv1a_64(bytes),
        })
    }

    /// The profile exactly as it was given, ready to embed in a file.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The profile's own name for itself, for example "sRGB IEC61966-2.1".
    pub fn description(&self) -> &str {
        &self.description
    }

    /// True for a single-channel (greyscale) profile.
    pub fn is_gray(&self) -> bool {
        self.space == Space::Gray
    }

    /// A hash of the bytes, the same on every run and machine. Used in cache
    /// keys.
    ///
    /// Known limit (IH-13, accepted by Ste at the stage 1 review): it is a
    /// 64-bit FNV-1a, not a cryptographic hash, so a profile made on purpose
    /// to collide with another could be given that one's cached transform
    /// or reduced levels. The user would have to load such a file; the
    /// worst outcome is their photo drawn in the wrong colours, and no file
    /// is ever changed.
    pub fn hash(&self) -> u64 {
        self.hash
    }

    pub(crate) fn space(&self) -> Space {
        self.space
    }

    pub fn srgb() -> Self {
        static P: OnceLock<IccProfile> = OnceLock::new();
        builtin(&P, include_bytes!("../profiles/srgb.icc"))
    }

    pub fn adobe_rgb() -> Self {
        static P: OnceLock<IccProfile> = OnceLock::new();
        builtin(&P, include_bytes!("../profiles/adobe_rgb.icc"))
    }

    pub fn prophoto() -> Self {
        static P: OnceLock<IccProfile> = OnceLock::new();
        builtin(&P, include_bytes!("../profiles/prophoto.icc"))
    }

    pub fn display_p3() -> Self {
        static P: OnceLock<IccProfile> = OnceLock::new();
        builtin(&P, include_bytes!("../profiles/display_p3.icc"))
    }

    pub fn gray_gamma22() -> Self {
        static P: OnceLock<IccProfile> = OnceLock::new();
        builtin(&P, include_bytes!("../profiles/gray_gamma22.icc"))
    }

    pub fn linear_adobe_rgb() -> Self {
        static P: OnceLock<IccProfile> = OnceLock::new();
        builtin(&P, include_bytes!("../profiles/linear_adobe_rgb.icc"))
    }

    pub fn linear_gray() -> Self {
        static P: OnceLock<IccProfile> = OnceLock::new();
        builtin(&P, include_bytes!("../profiles/linear_gray.icc"))
    }

    /// The RGB working space: linear, ProPhoto primaries, D50.
    pub(crate) fn working_rgb() -> Self {
        static P: OnceLock<IccProfile> = OnceLock::new();
        builtin(&P, include_bytes!("../profiles/linear_prophoto.icc"))
    }

    /// The grey working space: linear luminance, D50.
    pub(crate) fn working_gray() -> Self {
        Self::linear_gray()
    }
}

/// Parses a built-in profile once and hands out cheap copies afterwards.
fn builtin(cell: &'static OnceLock<IccProfile>, bytes: &'static [u8]) -> IccProfile {
    cell.get_or_init(|| {
        // The built-in files are fixed at build time and every one is opened
        // by the tests, so a failure here cannot happen in a released build.
        IccProfile::from_bytes(bytes).expect("built-in colour profile is valid")
    })
    .clone()
}

/// FNV-1a, 64-bit. Chosen because its result is fixed by its definition, so
/// it never changes between runs, machines or compiler versions.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
