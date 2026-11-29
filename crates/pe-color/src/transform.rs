//! Conversions between a profile's encoded values and the working space.

use std::sync::Mutex;

use lcms2::{DisallowCache, Flags, Intent, PixelFormat, Pod, Profile, ThreadContext, Transform};

use crate::ColorError;
use crate::profiles::{IccProfile, Space};

/// How many channels the pixel data has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ch {
    Gray,
    Rgb,
}

/// One lcms2 transform together with the context it was made in.
///
/// lcms2 marks a transform `Send + Sync` when it has its own `ThreadContext`
/// and the one-pixel cache is switched off; both are done here. The context
/// has to outlive the transform, so it is kept alongside. It is never touched
/// again; the `Mutex` is there only because a bare `ThreadContext` is not
/// `Sync`.
struct Link<I, O> {
    // Declared first so that it is dropped before the context.
    transform: Transform<I, O, ThreadContext, DisallowCache>,
    _context: Mutex<ThreadContext>,
}

impl<I: Copy + Pod, O: Copy + Pod> Link<I, O> {
    /// Relative colorimetric with black-point compensation, as the design
    /// requires for every conversion.
    fn new(
        src: &IccProfile,
        src_format: PixelFormat,
        dst: &IccProfile,
        dst_format: PixelFormat,
    ) -> Result<Self, ColorError> {
        let context = ThreadContext::new();
        let src_profile = open(&context, src)?;
        let dst_profile = open(&context, dst)?;
        let transform = Transform::new_flags_context(
            &context,
            &src_profile,
            src_format,
            &dst_profile,
            dst_format,
            Intent::RelativeColorimetric,
            Flags::NO_CACHE | Flags::BLACKPOINT_COMPENSATION,
        )
        .map_err(|_| ColorError::Mismatch("it can't be used for this conversion".to_string()))?;
        Ok(Self {
            transform,
            _context: Mutex::new(context),
        })
    }

    fn run(&self, src: &[I], dst: &mut [O]) {
        assert_eq!(
            src.len(),
            dst.len(),
            "source and destination pixel counts differ"
        );
        // lcms2 counts pixels in a u32, so very long runs go in pieces.
        const PIECE: usize = 1 << 24;
        for (s, d) in src.chunks(PIECE).zip(dst.chunks_mut(PIECE)) {
            self.transform.transform_pixels(s, d);
        }
    }
}

impl<I, O> std::fmt::Debug for Link<I, O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.transform.fmt(f)
    }
}

fn open(
    context: &ThreadContext,
    profile: &IccProfile,
) -> Result<Profile<ThreadContext>, ColorError> {
    Profile::new_icc_context(context, profile.bytes()).map_err(|_| ColorError::BadProfile)
}

/// Checks that a profile describes the kind of pixels it is being used for.
fn check_kind(profile: &IccProfile, ch: Ch) -> Result<(), ColorError> {
    match (ch, profile.space()) {
        (Ch::Gray, Space::Gray) | (Ch::Rgb, Space::Rgb) => Ok(()),
        (Ch::Gray, _) => Err(ColorError::Mismatch(
            "a black-and-white image needs a greyscale profile".to_string(),
        )),
        (Ch::Rgb, _) => Err(ColorError::Mismatch(
            "a colour image needs an RGB profile".to_string(),
        )),
    }
}

pub(crate) fn rgb<T>(values: &[T]) -> &[[T; 3]] {
    let (pixels, rest) = values.as_chunks::<3>();
    assert!(rest.is_empty(), "RGB data is not a whole number of pixels");
    pixels
}

pub(crate) fn rgb_mut<T>(values: &mut [T]) -> &mut [[T; 3]] {
    let (pixels, rest) = values.as_chunks_mut::<3>();
    assert!(rest.is_empty(), "RGB data is not a whole number of pixels");
    pixels
}

/// Encoded integers in a source profile → linear working `f32` (1 channel for
/// grey, 3 interleaved for RGB). Nothing is clamped: a colour outside the
/// working primaries comes out below 0 or above 1.
#[derive(Debug)]
pub struct ToWorking {
    inner: ToInner,
}

#[derive(Debug)]
enum ToInner {
    Gray {
        from_u8: Link<u8, f32>,
        from_u16: Link<u16, f32>,
    },
    Rgb {
        from_u8: Link<[u8; 3], [f32; 3]>,
        from_u16: Link<[u16; 3], [f32; 3]>,
    },
}

impl ToWorking {
    /// `ch` is the layout of the image; `src` must be a profile of that kind.
    pub fn new(src: &IccProfile, ch: Ch) -> Result<Self, ColorError> {
        check_kind(src, ch)?;
        let inner = match ch {
            Ch::Gray => {
                let working = IccProfile::working_gray();
                ToInner::Gray {
                    from_u8: Link::new(src, PixelFormat::GRAY_8, &working, PixelFormat::GRAY_FLT)?,
                    from_u16: Link::new(
                        src,
                        PixelFormat::GRAY_16,
                        &working,
                        PixelFormat::GRAY_FLT,
                    )?,
                }
            }
            Ch::Rgb => {
                let working = IccProfile::working_rgb();
                ToInner::Rgb {
                    from_u8: Link::new(src, PixelFormat::RGB_8, &working, PixelFormat::RGB_FLT)?,
                    from_u16: Link::new(src, PixelFormat::RGB_16, &working, PixelFormat::RGB_FLT)?,
                }
            }
        };
        Ok(Self { inner })
    }

    /// The 3x3 matrix this transform applies to an RGB profile's values, as
    /// `[row][column]` on values in 0..=1: working = matrix x source. Read off
    /// the transform from the three unit inputs, so the coefficients are as
    /// exact as Little CMS gives them, held in f64. `None` unless `profile` is
    /// a linear RGB matrix profile: its black must stay black and a few
    /// probes (half-scale and mixed values) must come out as the matrix
    /// predicts, which a curved profile such as sRGB does not.
    pub fn matrix_of(profile: &IccProfile) -> Option<[[f64; 3]; 3]> {
        let to = ToWorking::new(profile, Ch::Rgb).ok()?;
        let probe = |code: [u16; 3]| {
            let mut out = [0.0_f32; 3];
            to.apply_u16(&code, &mut out);
            out.map(f64::from)
        };
        let unit = f64::from(u16::MAX);
        let mut m = [[0.0_f64; 3]; 3];
        for col in 0..3 {
            let mut code = [0_u16; 3];
            code[col] = u16::MAX;
            let out = probe(code);
            for row in 0..3 {
                m[row][col] = out[row];
            }
        }
        let predicted = |code: [u16; 3]| {
            let mut out = [0.0_f64; 3];
            for (row, o) in out.iter_mut().enumerate() {
                *o = (0..3).map(|c| m[row][c] * f64::from(code[c]) / unit).sum();
            }
            out
        };
        let probes: [[u16; 3]; 6] = [
            [0, 0, 0],
            [32768, 0, 0],
            [0, 16384, 0],
            [0, 0, 49152],
            [65535, 65535, 65535],
            [20000, 40000, 60000],
        ];
        for code in probes {
            let got = probe(code);
            let want = predicted(code);
            if got.iter().zip(&want).any(|(g, w)| (g - w).abs() > 2.0e-4) {
                return None;
            }
        }
        Some(m)
    }

    /// # Panics
    /// If the slices differ in length, or RGB data is not a multiple of 3.
    pub fn apply_u8(&self, src: &[u8], dst: &mut [f32]) {
        match &self.inner {
            ToInner::Gray { from_u8, .. } => from_u8.run(src, dst),
            ToInner::Rgb { from_u8, .. } => from_u8.run(rgb(src), rgb_mut(dst)),
        }
    }

    /// # Panics
    /// If the slices differ in length, or RGB data is not a multiple of 3.
    pub fn apply_u16(&self, src: &[u16], dst: &mut [f32]) {
        match &self.inner {
            ToInner::Gray { from_u16, .. } => from_u16.run(src, dst),
            ToInner::Rgb { from_u16, .. } => from_u16.run(rgb(src), rgb_mut(dst)),
        }
    }
}

/// Working `f32` → destination-profile encoded `f32` in 0..=1 (clamped here,
/// and only here).
#[derive(Debug)]
pub struct FromWorking {
    inner: FromInner,
}

#[derive(Debug)]
enum FromInner {
    GrayToGray(Link<f32, f32>),
    GrayToRgb(Link<f32, [f32; 3]>),
    RgbToRgb(Link<[f32; 3], [f32; 3]>),
    RgbToGray(Link<[f32; 3], f32>),
}

impl FromWorking {
    /// `src_ch` is the layout of the working data and `dst_ch` the layout
    /// wanted; `dst` must be a profile of the `dst_ch` kind. Grey working data
    /// sent to an RGB profile becomes that profile's neutral grey.
    pub fn new(dst: &IccProfile, src_ch: Ch, dst_ch: Ch) -> Result<Self, ColorError> {
        check_kind(dst, dst_ch)?;
        let gray = IccProfile::working_gray();
        let rgb = IccProfile::working_rgb();
        let (gray_f, rgb_f) = (PixelFormat::GRAY_FLT, PixelFormat::RGB_FLT);
        let inner = match (src_ch, dst_ch) {
            (Ch::Gray, Ch::Gray) => FromInner::GrayToGray(Link::new(&gray, gray_f, dst, gray_f)?),
            (Ch::Gray, Ch::Rgb) => FromInner::GrayToRgb(Link::new(&gray, gray_f, dst, rgb_f)?),
            (Ch::Rgb, Ch::Rgb) => FromInner::RgbToRgb(Link::new(&rgb, rgb_f, dst, rgb_f)?),
            (Ch::Rgb, Ch::Gray) => FromInner::RgbToGray(Link::new(&rgb, rgb_f, dst, gray_f)?),
        };
        Ok(Self { inner })
    }

    /// # Panics
    /// If the slices do not hold the same number of pixels.
    pub fn apply(&self, src: &[f32], dst: &mut [f32]) {
        match &self.inner {
            FromInner::GrayToGray(link) => link.run(src, dst),
            FromInner::GrayToRgb(link) => link.run(src, rgb_mut(dst)),
            FromInner::RgbToRgb(link) => link.run(rgb(src), rgb_mut(dst)),
            FromInner::RgbToGray(link) => link.run(rgb(src), dst),
        }
        for v in dst.iter_mut() {
            // `clamp` alone would leave a NaN as NaN.
            *v = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
        }
        if matches!(self.inner, FromInner::GrayToRgb(_)) {
            make_neutrals_exact(rgb_mut(dst));
        }
    }
}

/// How close a pixel's three channels must be for the pixel to count as a
/// neutral grey whose channels differ only by float rounding.
const NEUTRAL_EPSILON: f32 = 1e-4;

/// Grey sent to an ordinary RGB profile should come out with three equal
/// channels, but float rounding leaves them a hair apart (up to about 1.6e-5
/// measured). That is enough for the shared dither noise to tip one channel
/// and not the others, which shows as colour speckle. Where the channels are
/// that close, all three take the green value. A profile whose neutral really
/// is uneven (a calibrated display with a curve per channel) differs by far
/// more and is left alone.
pub(crate) fn make_neutrals_exact(pixels: &mut [[f32; 3]]) {
    for px in pixels {
        let [r, g, b] = *px;
        if r.max(g).max(b) - r.min(g).min(b) <= NEUTRAL_EPSILON {
            *px = [g; 3];
        }
    }
}
