//! Writes the built-in ICC profiles into `crates/pe-color/profiles/`.
//!
//! The committed `.icc` files were made by running this once
//! (`cargo run -p pe-color --example make_profiles`). It is kept so that
//! anyone can see exactly where the bytes came from. The app never runs it:
//! it loads the committed files, so their bytes are the same everywhere.
//!
//! Every profile is an ICC v4 matrix (or grey) profile with parametric
//! curves, a fixed creation date, an explicit description and copyright,
//! and its MD5 profile id filled in.

use std::error::Error;
use std::path::PathBuf;

use lcms2::{CIExyY, CIExyYTRIPLE, Locale, MLU, Profile, Tag, TagSignature, ToneCurve};

const COPYRIGHT: &str = "No copyright, use freely.";

/// Creation date written into every header: 2026-11-12 00:00:00 UTC.
const CREATED: [u16; 6] = [2026, 11, 12, 0, 0, 0];

const D65: CIExyY = CIExyY {
    x: 0.3127,
    y: 0.3290,
    Y: 1.0,
};
const D50: CIExyY = CIExyY {
    x: 0.3457,
    y: 0.3585,
    Y: 1.0,
};

const fn xy(x: f64, y: f64) -> CIExyY {
    CIExyY { x, y, Y: 1.0 }
}

const SRGB_PRIMARIES: CIExyYTRIPLE = CIExyYTRIPLE {
    Red: xy(0.64, 0.33),
    Green: xy(0.30, 0.60),
    Blue: xy(0.15, 0.06),
};
const ADOBE_PRIMARIES: CIExyYTRIPLE = CIExyYTRIPLE {
    Red: xy(0.64, 0.33),
    Green: xy(0.21, 0.71),
    Blue: xy(0.15, 0.06),
};
const P3_PRIMARIES: CIExyYTRIPLE = CIExyYTRIPLE {
    Red: xy(0.680, 0.320),
    Green: xy(0.265, 0.690),
    Blue: xy(0.150, 0.060),
};
const PROPHOTO_PRIMARIES: CIExyYTRIPLE = CIExyYTRIPLE {
    Red: xy(0.7347, 0.2653),
    Green: xy(0.1596, 0.8404),
    Blue: xy(0.0366, 0.0001),
};

/// Adobe RGB (1998) defines its gamma as exactly 563/256.
const ADOBE_GAMMA: f64 = 563.0 / 256.0;

fn srgb_curve() -> Result<ToneCurve, Box<dyn Error>> {
    // IEC 61966-2.1, as lcms2's own sRGB profile states it.
    let params = [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045];
    Ok(ToneCurve::new_parametric(4, &params)?)
}

fn text_tag(profile: &mut Profile, tag: TagSignature, text: &str) -> Result<(), Box<dyn Error>> {
    let mut mlu = MLU::new(1);
    if !mlu.set_text_ascii(text, Locale::new("en_US")) {
        return Err(format!("could not set text {text:?}").into());
    }
    if !profile.write_tag(tag, Tag::MLU(&mlu)) {
        return Err(format!("could not write tag {tag:?}").into());
    }
    Ok(())
}

/// Adds the text tags, fixes the creation date and fills in the profile id.
fn finish(mut profile: Profile, description: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    text_tag(
        &mut profile,
        TagSignature::ProfileDescriptionTag,
        description,
    )?;
    text_tag(&mut profile, TagSignature::CopyrightTag, COPYRIGHT)?;
    let mut bytes = profile.icc()?;
    // Bytes 24..36 of an ICC header hold the creation date as six
    // big-endian u16 values. lcms2 writes "now"; a fixed date makes the
    // output the same on every run.
    for (i, part) in CREATED.iter().enumerate() {
        bytes[24 + i * 2..26 + i * 2].copy_from_slice(&part.to_be_bytes());
    }
    // Bytes 40..44 name the platform lcms2 was built on. Zero ("none") keeps
    // the output the same whichever machine runs this.
    bytes[40..44].fill(0);
    let mut dated = Profile::new_icc(&bytes)?;
    dated.set_default_profile_id();
    Ok(dated.icc()?)
}

fn rgb(
    description: &str,
    white: &CIExyY,
    primaries: &CIExyYTRIPLE,
    curve: &ToneCurve,
) -> Result<Vec<u8>, Box<dyn Error>> {
    let profile = Profile::new_rgb(white, primaries, &[curve, curve, curve])?;
    finish(profile, description)
}

fn gray(description: &str, curve: &ToneCurve) -> Result<Vec<u8>, Box<dyn Error>> {
    finish(Profile::new_gray(&D50, curve)?, description)
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = match std::env::args_os().nth(1) {
        Some(arg) => PathBuf::from(arg),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("profiles"),
    };
    std::fs::create_dir_all(&dir)?;

    let srgb = srgb_curve()?;
    let linear = ToneCurve::new(1.0);
    let files = [
        (
            "srgb.icc",
            rgb("sRGB IEC61966-2.1", &D65, &SRGB_PRIMARIES, &srgb)?,
        ),
        (
            "adobe_rgb.icc",
            rgb(
                "Adobe RGB (1998) compatible",
                &D65,
                &ADOBE_PRIMARIES,
                &ToneCurve::new(ADOBE_GAMMA),
            )?,
        ),
        (
            "prophoto.icc",
            rgb(
                "ProPhoto RGB (ROMM) compatible",
                &D50,
                &PROPHOTO_PRIMARIES,
                &ToneCurve::new(1.8),
            )?,
        ),
        (
            "display_p3.icc",
            rgb("Display P3 compatible", &D65, &P3_PRIMARIES, &srgb)?,
        ),
        (
            "gray_gamma22.icc",
            gray("Gray Gamma 2.2", &ToneCurve::new(2.2))?,
        ),
        (
            "linear_adobe_rgb.icc",
            rgb("Linear Adobe RGB", &D65, &ADOBE_PRIMARIES, &linear)?,
        ),
        ("linear_gray.icc", gray("Linear Gray", &linear)?),
        (
            "linear_prophoto.icc",
            rgb("Linear ProPhoto RGB", &D50, &PROPHOTO_PRIMARIES, &linear)?,
        ),
    ];
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, &bytes)?;
        println!("{} ({} bytes)", path.display(), bytes.len());
    }
    Ok(())
}
