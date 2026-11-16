//! Screen profiles made for tests: the kinds the fast display path must
//! match (Task 9) and the kinds it must refuse. Not for use in the app.

use lcms2::{CIExyY, CIExyYTRIPLE, Profile, ToneCurve};

use crate::IccProfile;

fn xy(x: f64, y: f64) -> CIExyY {
    CIExyY { x, y, Y: 1.0 }
}

fn bytes_of(profile: &Profile) -> IccProfile {
    let bytes = profile.icc().expect("a made profile can be saved");
    IccProfile::from_bytes(&bytes).expect("a made profile can be read")
}

/// `points` samples of `f` over 0..=1, as a 16-bit table.
fn sampled(points: usize, f: impl Fn(f64) -> f64) -> ToneCurve {
    let last = (points - 1) as f64;
    let table: Vec<u16> = (0..points)
        .map(|i| (f(i as f64 / last).clamp(0.0, 1.0) * 65535.0).round() as u16)
        .collect();
    ToneCurve::new_tabulated(&table)
}

/// The sRGB curve, display value to light.
fn srgb_curve(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn display_p3_primaries() -> CIExyYTRIPLE {
    CIExyYTRIPLE {
        Red: xy(0.680, 0.320),
        Green: xy(0.265, 0.690),
        Blue: xy(0.150, 0.060),
    }
}

/// Like a Mac's own screen profile ("Color LCD") and Windows' built-in
/// "sRGB Color Space Profile.icm": matrix and curves, D65 white, each curve
/// the sRGB curve sampled at 1024 points. Display P3 primaries.
pub fn sampled_srgb_curves() -> IccProfile {
    let curve = sampled(1024, srgb_curve);
    let profile = Profile::new_rgb(
        &xy(0.3127, 0.3290),
        &display_p3_primaries(),
        &[&curve, &curve, &curve],
    )
    .expect("the profile is made");
    bytes_of(&profile)
}

/// What a calibrator writes: matrix and curves, a white that isn't a
/// standard one, and a different 1024-point sampled power curve for each
/// channel.
pub fn calibrator() -> IccProfile {
    let primaries = CIExyYTRIPLE {
        Red: xy(0.655, 0.330),
        Green: xy(0.300, 0.610),
        Blue: xy(0.152, 0.058),
    };
    let red = sampled(1024, |v| v.powf(2.12));
    let green = sampled(1024, |v| v.powf(2.2));
    let blue = sampled(1024, |v| v.powf(2.31));
    let profile = Profile::new_rgb(&xy(0.3020, 0.3150), &primaries, &[&red, &green, &blue])
        .expect("the profile is made");
    bytes_of(&profile)
}

/// Matrix and curves whose black is not zero: each curve starts above 0,
/// so black-point compensation is not a no-op.
pub fn lifted_black() -> IccProfile {
    let curve = sampled(1024, |v| 0.01 + 0.99 * srgb_curve(v));
    let profile = Profile::new_rgb(
        &xy(0.3127, 0.3290),
        &display_p3_primaries(),
        &[&curve, &curve, &curve],
    )
    .expect("the profile is made");
    bytes_of(&profile)
}

/// An sRGB profile that also has lookup tables, which Little CMS uses in
/// preference to its matrix and curves. Each table turns every channel
/// upside down, so it really draws differently from the matrix and curves.
pub fn with_lookup_tables() -> IccProfile {
    use lcms2_sys as ffi;
    use std::ptr;
    // SAFETY: plain use of the Little CMS API on objects made here: every
    // pointer is checked before use, the pipeline takes the stage, the
    // profile keeps its own copy of what is written, and each object made
    // is freed once.
    let bytes = unsafe {
        let flip = ffi::cmsBuildTabulatedToneCurve16(ptr::null_mut(), 2, [65535u16, 0].as_ptr());
        assert!(!flip.is_null(), "a curve is made");
        let curves = [flip.cast_const(); 3];
        let stage = ffi::cmsStageAllocToneCurves(ptr::null_mut(), 3, curves.as_ptr());
        ffi::cmsFreeToneCurve(flip);
        assert!(!stage.is_null(), "a stage is made");
        let lut = ffi::cmsPipelineAlloc(ptr::null_mut(), 3, 3);
        assert!(!lut.is_null(), "a pipeline is made");
        assert_ne!(
            ffi::cmsPipelineInsertStage(lut, ffi::StageLoc::AT_END, stage),
            0
        );
        let profile = ffi::cmsCreate_sRGBProfile();
        assert!(!profile.is_null(), "a profile is made");
        for sig in [
            ffi::TagSignature::AToB0Tag,
            ffi::TagSignature::AToB1Tag,
            ffi::TagSignature::BToA0Tag,
            ffi::TagSignature::BToA1Tag,
        ] {
            assert_ne!(
                ffi::cmsWriteTag(profile, sig, lut.cast()),
                0,
                "{sig:?} written"
            );
        }
        ffi::cmsPipelineFree(lut);
        let mut len = 0u32;
        assert_ne!(
            ffi::cmsSaveProfileToMem(profile, ptr::null_mut(), &mut len),
            0
        );
        let mut bytes = vec![0u8; len as usize];
        assert_ne!(
            ffi::cmsSaveProfileToMem(profile, bytes.as_mut_ptr().cast(), &mut len),
            0
        );
        ffi::cmsCloseProfile(profile);
        bytes
    };
    IccProfile::from_bytes(&bytes).expect("a made profile can be read")
}

/// Matrix and curves (Display P3 colorants, D65), the same 1,024-point
/// sampled curve `f` on each channel.
fn sampled_p3(f: impl Fn(f64) -> f64) -> IccProfile {
    let curve = sampled(1024, f);
    let profile = Profile::new_rgb(
        &xy(0.3127, 0.3290),
        &display_p3_primaries(),
        &[&curve, &curve, &curve],
    )
    .expect("the profile is made");
    bytes_of(&profile)
}

/// Sampled sRGB curves that reach full light at `at` of the input and
/// stay there (a white clipped by a calibration).
pub fn clipped_white(at: f64) -> IccProfile {
    sampled_p3(|v| (srgb_curve(v) / srgb_curve(at)).min(1.0))
}

/// Sampled sRGB curves with a flat stretch `width` long from `from`.
pub fn flat_stretch(from: f64, width: f64) -> IccProfile {
    sampled_p3(|v| {
        let x = if v < from {
            v
        } else if v < from + width {
            from
        } else {
            from + (v - from - width) * (1.0 - from) / (1.0 - from - width)
        };
        srgb_curve(x)
    })
}

/// The sRGB curve as parameters (ICC type 3), with the straight part's
/// slope times `factor`, so that the two pieces no longer meet at the knee.
pub fn knee_jump(factor: f64) -> IccProfile {
    parametric_p3(&[2.4, 1.0 / 1.055, 0.055 / 1.055, factor / 12.92, 0.04045])
}

/// ROMM RGB's own curve (macOS's "ROMM RGB" profile): a 1.8 power with a
/// straight part below 1/512 whose slope, 1/16, leaves a jump where the
/// two pieces meet.
pub fn romm_curve() -> IccProfile {
    parametric_p3(&[1.8, 1.0, 0.0, 1.0 / 16.0, 1.0 / 512.0])
}

/// Matrix and curves (Display P3 colorants, D65), the same ICC type 3
/// parametric curve on each channel.
fn parametric_p3(params: &[f64]) -> IccProfile {
    let curve = ToneCurve::new_parametric(4, params).expect("the curve is made");
    let profile = Profile::new_rgb(
        &xy(0.3127, 0.3290),
        &display_p3_primaries(),
        &[&curve, &curve, &curve],
    )
    .expect("the profile is made");
    bytes_of(&profile)
}
