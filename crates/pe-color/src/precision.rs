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
//! Measured on Windows (AMD Ryzen 5 5500U, x86_64), 2026-11-12: every figure
//! is identical to the macOS one. The plan calls for the larger of the two
//! platforms' figures; they are the same, so the constants stand.

/// A channel whose 16-bit value is at or below this may come back from a
/// round trip through the working space more than one step off.
///
/// Measured 120 on macOS and on Windows, rounded up to the next power of two.
pub const NEAR_BLACK_THRESHOLD_U16: u16 = 128;

/// The most 16-bit steps such a near-black channel may be off by. Channels
/// above [`NEAR_BLACK_THRESHOLD_U16`] must be within one step.
///
/// Measured 19 on macOS and on Windows, rounded up to the next power of two.
pub const NEAR_BLACK_MAX_ERROR_U16: u16 = 32;

/// 8-bit output: a channel whose 8-bit value is at or below this may come
/// back from a round trip through the working space changed. Channels above
/// it come back exactly as they went in.
///
/// This happens with Adobe RGB only. A channel at 0 or 1 beside bright
/// channels returns from the working space up to 0.074 of an 8-bit step
/// high (worst case found: `[0, 215, 225]`), which is more than the dither
/// in `quantize_u8` allows for, so the dither turns some of those 0s into
/// 1s. sRGB, ProPhoto, Display P3 and Gray Gamma 2.2 are exact everywhere.
/// The value is left as it is rather than snapped: this is a recorded limit,
/// not something corrected.
///
/// Checked by the test `eight_bit_identity_is_exact_except_adobe_near_black`
/// in `tests/color.rs`. On its grid (macOS, Apple M1 Pro, aarch64,
/// 2026-11-12) only channels at 0 changed; 1 is kept as the limit because a
/// channel at 1 is also returned slightly high. The same test passes on
/// Windows (AMD Ryzen 5 5500U, x86_64, 2026-11-12).
pub const NEAR_BLACK_THRESHOLD_U8: u8 = 1;

/// The most 8-bit steps such a near-black channel may change by.
///
/// Measured 1 on macOS; the test holding it to 1 passes on Windows too.
pub const NEAR_BLACK_MAX_ERROR_U8: u8 = 1;
