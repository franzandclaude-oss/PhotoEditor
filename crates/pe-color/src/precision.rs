//! How exact a round trip through the working space is, as measured.
//!
//! Sending a 16-bit value into the linear working space and straight back to
//! the same profile does not always return the same number. For a pure-gamma
//! profile whose primaries differ from the working space's (Adobe RGB), a
//! channel very near black can come back a few steps off when the pixel's
//! other channels are bright: an `f32` rounding error that is tiny in linear
//! light is stretched by the steep start of the gamma curve. This is far
//! below anything visible. A channel that is not near black is exact to
//! within one step.
//!
//! The figures come from the ignored test `measure_near_black_roundtrip` in
//! `tests/color.rs`, which sweeps every 16-bit value. The full table is in
//! `docs/superpowers/plans/2026-11-11-stage-1-results.md`.
//!
//! Measured on macOS (Apple M1 Pro, aarch64), 2026-11-12, worst case over
//! Adobe RGB, sRGB, ProPhoto and Gray Gamma 2.2:
//!
//! * highest channel value with an error of more than 1 step: **120**
//!   (Adobe RGB, red swept, green and blue at 65535);
//! * largest error anywhere: **19 steps** (Adobe RGB, a channel at 0 while
//!   another channel is bright);
//! * sRGB, ProPhoto and Gray Gamma 2.2: no error at all, anywhere.
//!
//! **Windows: not yet measured.** The plan calls for the larger of the two
//! platforms' figures. When the Windows run is done, raise these constants if
//! its figures round up to something larger, and add them here.

/// A channel whose 16-bit value is at or below this may come back from a
/// round trip through the working space more than one step off.
///
/// Measured 120 on macOS, rounded up to the next power of two.
/// Windows: not yet measured.
pub const NEAR_BLACK_THRESHOLD_U16: u16 = 128;

/// The most 16-bit steps such a near-black channel may be off by. Channels
/// above [`NEAR_BLACK_THRESHOLD_U16`] must be within one step.
///
/// Measured 19 on macOS, rounded up to the next power of two.
/// Windows: not yet measured.
pub const NEAR_BLACK_MAX_ERROR_U16: u16 = 32;
