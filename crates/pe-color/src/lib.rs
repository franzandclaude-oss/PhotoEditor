//! Colour for PhotoEditor: ICC profiles, conversions to and from the linear
//! working space, and the final step down to 8-bit or 16-bit integers.
//!
//! The working space is linear light with ProPhoto (ROMM) primaries and a D50
//! white, held as unbounded `f32`: values below 0 or above 1 are kept, and are
//! clamped only when [`FromWorking`] produces output. Grey images stay as one
//! channel of linear luminance.

mod fast_display;
mod profiles;
mod quantize;
mod transform;

pub mod precision;
#[cfg(feature = "test-profiles")]
#[doc(hidden)]
pub mod test_profiles;

pub use fast_display::{FastDisplay, Refusal};
pub use profiles::IccProfile;
pub use quantize::{quantize_u8, quantize_u16};
pub use transform::{Ch, FromWorking, ToWorking};

/// What can go wrong with a colour profile.
#[derive(Debug, thiserror::Error)]
pub enum ColorError {
    #[error("This colour profile can't be read.")]
    BadProfile,
    #[error("This colour profile doesn't suit this kind of image ({0}).")]
    Mismatch(String),
}
