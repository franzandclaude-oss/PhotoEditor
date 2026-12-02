//! Golden renders (design 12.1.2; plan, Task 17 step 0).
//!
//! Small generated scans go through `export` with fixed documents, and
//! each result is compared with a 16-bit TIFF committed in `tests/golden/`,
//! allowing ±2 of 65535 per sample. The same committed files must pass on
//! macOS and Windows: that is the check that the two computers render
//! alike. Three are stage 1's; two more (stage 2) have tone set; two (stage
//! 3) are converted raw negatives with a hand trim.
//!
//! A golden file is only ever written on purpose, by a reviewed commit,
//! and only the files named, separated by commas (R-C1):
//!
//! ```text
//! PE_REGEN_GOLDEN=conversion_colour.tif,conversion_bw.tif cargo test --release -p pe-engine --test golden
//! ```
//!
//! A file not named is never written, even when it is missing (that is a
//! failure), and an existing one is only compared. A name that is not one
//! of the golden files (the old `PE_REGEN_GOLDEN=1`, say) is refused and
//! writes nothing. Without the variable this test never writes into
//! `tests/golden/`.

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, colour_tone, load, progress, toned_tone, write_file};
use pe_color::IccProfile;
use pe_engine::{
    Conversion, Destination, Develop, EditDoc, ExportFormat, ExportSize, ExportSpec, Geometry,
    InputProfileChoice, Levels, Linearizer, Notice, OutputProfile, Renderer, ScanMemory, TileCache,
    Tone, classify, export, render_preview, resolve_input_profile,
};
use pe_io::{Channels, SampleDepth, Samples, TiffSource};
use pe_testkit::{Chan, Depth, Endian, NegSpec, PageSpec, Strips, negative, write_tiff};
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const WIDTH: u32 = 96;
const HEIGHT: u32 = 64;
/// Allowed difference per sample, in 16-bit steps.
const TOLERANCE: u16 = 2;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// Every golden file there is.
const GOLDEN_FILES: [&str; 7] = [
    "srgb8_to_adobe16.tif",
    "adobe16_cw_resized.tif",
    "gray8_untagged.tif",
    "tone_colour.tif",
    "tone_bw_toned.tif",
    "conversion_colour.tif",
    "conversion_bw.tif",
];

/// The files `PE_REGEN_GOLDEN` names, separated by commas.
fn named_for_writing() -> Vec<String> {
    std::env::var("PE_REGEN_GOLDEN")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect()
}

/// One golden case: the scan it starts from, what is done to it, and the
/// file it must match.
#[derive(Clone)]
struct Case {
    golden: &'static str,
    depth: Depth,
    chan: Chan,
    icc: Option<IccProfile>,
    quarter_turns: u8,
    size: ExportSize,
    profile: OutputProfile,
    /// The notice opening this scan gives.
    notice: Option<Notice>,
    tone: Tone,
    /// A generated raw negative in place of the generated positive: the
    /// scan is this negative, and the document carries the conversion and
    /// the hand trim (stage 3, Task 17 step 1).
    negative: Option<RawNegative>,
}

/// A raw negative case: the generated scan, a set conversion and a trim.
#[derive(Clone)]
struct RawNegative {
    spec: NegSpec,
    conversion: Conversion,
    trim: pe_engine::Trim,
}

/// Exports the case's scan and returns the exported file. The folder lives
/// as long as the value.
fn render(case: &Case) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let bytes = match &case.negative {
        Some(raw) => negative(&raw.spec),
        None => {
            let page = PageSpec {
                strips: Strips::Rows(16),
                icc: case.icc.as_ref().map(|p| p.bytes().to_vec()),
                dpi: Some(300.0),
                ..PageSpec::new(WIDTH, HEIGHT, case.depth, case.chan)
            };
            write_tiff(&[page], Endian::Little)
        }
    };
    let path = write_file(dir.path(), "scan.tif", &bytes);
    let mem = ScanMemory::new(256 * MIB);
    let scan = load(&path, &mem, &Linearizer::identity())
        .unwrap()
        .level0_only();

    // The document as the app starts it, then the case's turn.
    let channels = match case.chan {
        Chan::Gray => Channels::Gray,
        Chan::Rgb => Channels::Rgb,
    };
    let doc = EditDoc {
        film: classify(&scan.meta, channels, None),
        input_profile: InputProfileChoice::Auto,
        geometry: Geometry {
            quarter_turns: case.quarter_turns,
            trim: case.negative.as_ref().map(|raw| raw.trim),
        },
        tone: case.tone.clone(),
        conversion: case.negative.as_ref().map(|raw| raw.conversion.clone()),
    };
    let (_, notice) = resolve_input_profile(&scan.meta, channels, &doc).unwrap();
    assert_eq!(notice, case.notice, "{}", case.golden);

    let renderer = Renderer::new(scan.clone(), Arc::new(TileCache::new(16 * MIB)));
    let spec = ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: true,
        },
        size: case.size.clone(),
        profile: case.profile.clone(),
    };
    let dest = dir.path().join("out.tif");
    let cancel = AtomicBool::new(false);
    export(
        &renderer,
        &scan,
        &doc,
        &spec,
        None,
        &dest,
        Destination::Absent,
        &mem,
        &progress(&cancel),
    )
    .unwrap();
    (dir, dest)
}

/// What is compared: size, channels, depth, profile and every sample.
struct Picture {
    width: u32,
    height: u32,
    channels: Channels,
    depth: SampleDepth,
    icc: Option<Vec<u8>>,
    samples: Vec<u16>,
}

fn read(path: &Path) -> Picture {
    let mut tiff = TiffSource::open(BufReader::new(fs::File::open(path).unwrap())).unwrap();
    let page = tiff.image_page().clone();
    let Samples::U16(samples) = tiff.read_rows(page.index, 0, page.height).unwrap() else {
        panic!("{}: not 16-bit", path.display())
    };
    Picture {
        width: page.width,
        height: page.height,
        channels: page.channels,
        depth: page.depth,
        icc: tiff.meta().icc.clone(),
        samples,
    }
}

fn check(case: &Case) {
    check_in(case, &golden_dir(), &named_for_writing());
}

/// Checks `case` against its file in `dir`, or writes that file if, and
/// only if, `named` names it.
///
/// A name that is not a golden file is refused before anything is written,
/// so the old `PE_REGEN_GOLDEN=1` writes nothing.
fn check_in(case: &Case, dir: &Path, named: &[String]) {
    if let Some(unknown) = named.iter().find(|n| !GOLDEN_FILES.contains(&n.as_str())) {
        panic!(
            "PE_REGEN_GOLDEN names {unknown:?}, which is not a golden file. Name the files to \
             write, separated by commas, from: {}",
            GOLDEN_FILES.join(", ")
        );
    }
    let (_dir, out) = render(case);
    let golden = dir.join(case.golden);
    if named.iter().any(|n| n == case.golden) {
        fs::create_dir_all(dir).unwrap();
        fs::copy(&out, &golden).unwrap();
        println!("wrote {}", golden.display());
        return;
    }
    assert!(
        golden.is_file(),
        "{} is missing; see this file's header for how golden files are made",
        golden.display()
    );
    let (want, have) = (read(&golden), read(&out));
    let name = case.golden;
    assert_eq!(
        (have.width, have.height),
        (want.width, want.height),
        "{name}"
    );
    assert_eq!(have.channels, want.channels, "{name}");
    assert_eq!(have.depth, want.depth, "{name}");
    assert_eq!(have.icc, want.icc, "{name}: profile");
    assert_eq!(have.samples.len(), want.samples.len(), "{name}");
    let spp = match want.channels {
        Channels::Gray => 1,
        Channels::Rgb => 3,
    };
    let mut worst = 0;
    for (i, (h, w)) in have.samples.iter().zip(&want.samples).enumerate() {
        let diff = h.abs_diff(*w);
        worst = worst.max(diff);
        let pixel = i / spp;
        let (x, y) = (pixel as u32 % want.width, pixel as u32 / want.width);
        assert!(
            diff <= TOLERANCE,
            "{name}: ({x},{y}) channel {}: golden {w}, now {h}",
            i % spp
        );
    }
    println!("{name}: matches, largest difference {worst}");
}

#[test]
fn golden_srgb_8bit_to_adobe_rgb() {
    check(&stage_1_cases()[0]);
}

#[test]
fn golden_adobe_16bit_turned_and_resized() {
    check(&stage_1_cases()[1]);
}

#[test]
fn golden_untagged_gray_8bit() {
    check(&stage_1_cases()[2]);
}

/// Balance, Levels, Curves and saturation on the 8-bit sRGB scan.
fn tone_colour_case() -> Case {
    Case {
        golden: "tone_colour.tif",
        tone: colour_tone(),
        ..stage_1_cases()[0].clone()
    }
}

/// Black-and-white and split toning on the 16-bit scan, turned and
/// resized: three channels again after the toning.
fn tone_bw_toned_case() -> Case {
    let mut tone = toned_tone();
    tone.levels = Levels::default();
    Case {
        golden: "tone_bw_toned.tif",
        tone,
        ..stage_1_cases()[1].clone()
    }
}

#[test]
fn golden_tone_colour() {
    check(&tone_colour_case());
}

#[test]
fn golden_tone_bw_toned() {
    check(&tone_bw_toned_case());
}

/// A raw negative (stage 3): 192 × 144 with a 20 pixel border, a set
/// conversion, a hand trim that is not the whole scan on any side (it cuts
/// into the picture on the left, top and bottom and keeps a strip of border
/// on the right) and a little tone.
fn raw_negative(channels: u8) -> RawNegative {
    RawNegative {
        spec: NegSpec {
            channels,
            border: [20; 4],
            ..NegSpec::new(192, 144, [0.6, 0.4, 0.2])
        },
        conversion: Conversion {
            base: [0.6, 0.4, 0.2],
            base_from: pe_engine::BaseFrom::Border,
            shadows: [0.05, 0.06, 0.07],
            highlights: [1.7, 1.8, 1.9],
            shadow_balance: [4.0, 0.0, -4.0],
            highlight_balance: [0.0, 3.0, 0.0],
            exposure: 0.25,
            contrast: 10.0,
            ..Conversion::default()
        },
        trim: pe_engine::Trim {
            x0: 28,
            y0: 32,
            x1: 180,
            y1: 120,
        },
    }
}

/// The negative's size and format as an export: Adobe RGB for colour, the
/// scan's own (Gray Gamma 2.2) for grey.
fn conversion_case(golden: &'static str, channels: u8) -> Case {
    let mut tone = Tone::default();
    tone.levels.master.gamma = 1.1;
    Case {
        golden,
        depth: Depth::U16,
        chan: if channels == 1 { Chan::Gray } else { Chan::Rgb },
        icc: None,
        quarter_turns: 0,
        size: ExportSize::Original,
        profile: if channels == 1 {
            OutputProfile::Source
        } else {
            OutputProfile::AdobeRgb
        },
        notice: None,
        tone,
        negative: Some(raw_negative(channels)),
    }
}

#[test]
fn golden_conversion_colour() {
    check(&conversion_case("conversion_colour.tif", 3));
}

#[test]
fn golden_conversion_bw() {
    check(&conversion_case("conversion_bw.tif", 1));
}

/// Writing one golden file leaves every other alone, and an existing file
/// that isn't named is compared, never written (R-C1).
#[test]
fn regenerating_one_golden_never_touches_the_others() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let [srgb8, _, gray8] = stage_1_cases();
    let dir = tempfile::tempdir().unwrap();
    let kept = dir.path().join(srgb8.golden);
    let untouched = b"not a TIFF; never to be written";
    fs::write(&kept, untouched).unwrap();
    let only = |case: &Case| vec![case.golden.to_string()];

    // Naming one file writes that file.
    check_in(&gray8, dir.path(), &only(&gray8));
    assert!(dir.path().join(gray8.golden).is_file());
    assert_eq!(fs::read(&kept).unwrap(), untouched);

    // An existing file not named is only compared: here it fails, and is
    // left as it was.
    let compared = catch_unwind(AssertUnwindSafe(|| {
        check_in(&srgb8, dir.path(), &only(&gray8));
    }));
    assert!(compared.is_err(), "a file that isn't a TIFF matched");
    assert_eq!(fs::read(&kept).unwrap(), untouched);

    // A missing file not named is a failure, not a new file.
    let other = tempfile::tempdir().unwrap();
    let missing = catch_unwind(AssertUnwindSafe(|| {
        check_in(&gray8, other.path(), &only(&srgb8));
    }));
    assert!(missing.is_err());
    assert!(!other.path().join(gray8.golden).exists());

    // The old `PE_REGEN_GOLDEN=1` names no file: it writes nothing.
    for case in [&srgb8, &gray8] {
        let old = catch_unwind(AssertUnwindSafe(|| {
            check_in(case, other.path(), &["1".to_string()]);
        }));
        assert!(old.is_err());
    }
    assert_eq!(fs::read(&kept).unwrap(), untouched);
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}

// ------------------------------------- identity (stage 2, Task 8, step 1)

/// Scan sizes the identity check runs each golden document at: the golden
/// size, and one large enough for several tiles and reduced levels.
const IDENTITY_SIZES: [(u32, u32); 2] = [(WIDTH, HEIGHT), (1200, 800)];

/// What every stage 1 output gave, by the code before stage 2's Task 8,
/// on this system: one BLAKE3 hash per (document, scan size, output).
/// Printed by `PE_PRINT_IDENTITY_HASHES=1` (R-C12: one table per system,
/// each recorded from the same unchanged code).
///
/// **The display tiles ("tiles sRGB", "tiles Display P3") were
/// re-baselined** for the fast display path (Task 9, A4), on the Mac, in
/// their own commits: once when it was added, and once when its matrix
/// went to f64 per pixel (review I1); the Windows table holds the same new hashes, which
/// the PC must match exactly (the fast path is made to give the same bits
/// on every system). The preview and export hashes are still those
/// recorded before Task 8.
#[cfg(target_os = "macos")]
const IDENTITY_HASHES: &[(&str, &str)] = &[
    (
        "srgb8_to_adobe16.tif 96x64 tiles sRGB",
        "a6576405140d1eb834a76148b9b5efb4adf83aabebde1d1c313c3486a2fcd07f",
    ),
    (
        "srgb8_to_adobe16.tif 96x64 tiles Display P3",
        "ae5ed41251da9c2d0cafe583ce50707c2f6b06bd0f48659d1b30ce35d16b5815",
    ),
    (
        "srgb8_to_adobe16.tif 96x64 preview",
        "da2ca3581c577692180f7430261ae7ca7370cbb4a6a22d654cc22650f50139cf",
    ),
    (
        "srgb8_to_adobe16.tif 96x64 export 16-bit",
        "e6267260228442b3c5e8f77b2fe11954c59a279705ffe71281349797ce986067",
    ),
    (
        "srgb8_to_adobe16.tif 96x64 export 8-bit",
        "17433e4fbe2339c027449add502d8c8dd4d6e5fd5aace83429a3fdd5527f460e",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 tiles sRGB",
        "005179ccc8123d3f311c86b60c40c0da2aa38f9acf301ab89754b8ebd1a423f2",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 tiles Display P3",
        "148f2b405f5e362a58beb8a740f0b66dcea367593d84cf867457838031b1bcd9",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 preview",
        "b2ed73f7ff2a3c83baea38840e4933916a92e57003b6f2c198f1fd73073a18ea",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 export 16-bit",
        "7efa6d86a0a57de737a130ef1845cad5dabb0a8d7bf4579aefb7cad29f1a7d99",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 export 8-bit",
        "556f4fd86e312d084ae4911eb56799ad39b454f71ceac0cb4285f4e8ef4d357d",
    ),
    (
        "adobe16_cw_resized.tif 96x64 tiles sRGB",
        "e21067088aed3530b2ac42ef3b00129b7ef6025b03ac074de0426de7d76ff31b",
    ),
    (
        "adobe16_cw_resized.tif 96x64 tiles Display P3",
        "3d4df8452a33d4b26f3b0432118ee304841365b28ac23a59592f8ad470e6f738",
    ),
    (
        "adobe16_cw_resized.tif 96x64 preview",
        "49a1685ba647f96df6dba5d98a990e9a6a7a0b37a7c486bbc98b05410cdb304d",
    ),
    (
        "adobe16_cw_resized.tif 96x64 export 16-bit",
        "b476c4e85ee3d5c5f1f9677443df137d3c03b9fb0d8710377aa1d14d9db3afdc",
    ),
    (
        "adobe16_cw_resized.tif 96x64 export 8-bit",
        "64c3ef1bde239b7edd1c2ab945008b8d13191a39bc6825bf984422c891aca269",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 tiles sRGB",
        "0d915e4c11e08d8fce289efd472875920ec26df7c9fb9fca2a4a2e7c14d9ddeb",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 tiles Display P3",
        "86737a224508b9f59c7e80bec7aab607b5f28d9d60123b695a1d08fe91e15960",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 preview",
        "605e42819c591a1990182e50b04e237db7f3fd28406cee78e3e952418ad7934a",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 export 16-bit",
        "a46e8b00cbeba7615f084af832f1730d0fac135db4de36854b268196080ea713",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 export 8-bit",
        "e914aa961b3b56fb08b9b188fedd2a9bb5b8ae01ea5b92a93b15e8122841f47c",
    ),
    (
        "gray8_untagged.tif 96x64 tiles sRGB",
        "42cace4e85253abe3ee0bdc7ab8ed3fe034ccc71836a13bca3e39df93cbf43f8",
    ),
    (
        "gray8_untagged.tif 96x64 tiles Display P3",
        "0e837edb06fd5fa205a9185814893605f5427676fb6e3132fdcf354ec37e22c8",
    ),
    (
        "gray8_untagged.tif 96x64 preview",
        "a17b9b053d17fc48476bbae03ec192f7a7b8a44225825aa51756584ecc88a595",
    ),
    (
        "gray8_untagged.tif 96x64 export 16-bit",
        "2f98238e9b1dee9157a5ffc8a661e10ae29dd5e1996a80725fda6bf5139d4931",
    ),
    (
        "gray8_untagged.tif 96x64 export 8-bit",
        "3a50c19581c9f8aaa9ac0d65b0495579c39485037c55edd38d1f3ce6791d1580",
    ),
    (
        "gray8_untagged.tif 1200x800 tiles sRGB",
        "950e002596a3a1616cdfea89d4caa98033cf0efca659cc14182426af244c7169",
    ),
    (
        "gray8_untagged.tif 1200x800 tiles Display P3",
        "2ea26a603807bb149ee27bfcfccb38af150f60ab61700fede066b4cb1c2e9370",
    ),
    (
        "gray8_untagged.tif 1200x800 preview",
        "aacd518d36e4a0ba347c9bc283164618d2e9d90867311ea7d6b85069a3ce0880",
    ),
    (
        "gray8_untagged.tif 1200x800 export 16-bit",
        "3feeb83c802bdea100f05fae8e65cb11234a64d8765f03a4594de86c69f30c30",
    ),
    (
        "gray8_untagged.tif 1200x800 export 8-bit",
        "9939111e20fc4adaedd0c1763bac93685656f13444ea4ec128ee7403c8bbf176",
    ),
];

/// Windows: to be recorded on the PC from commit 10a7b97, the code before
/// Task 8 changed any rendering (the stage 2 handover says how). Until
/// then the test is ignored there.
#[cfg(windows)]
const IDENTITY_HASHES: &[(&str, &str)] = &[
    (
        "srgb8_to_adobe16.tif 96x64 tiles sRGB",
        "a6576405140d1eb834a76148b9b5efb4adf83aabebde1d1c313c3486a2fcd07f",
    ),
    (
        "srgb8_to_adobe16.tif 96x64 tiles Display P3",
        "ae5ed41251da9c2d0cafe583ce50707c2f6b06bd0f48659d1b30ce35d16b5815",
    ),
    (
        "srgb8_to_adobe16.tif 96x64 preview",
        "da2ca3581c577692180f7430261ae7ca7370cbb4a6a22d654cc22650f50139cf",
    ),
    (
        "srgb8_to_adobe16.tif 96x64 export 16-bit",
        "e6267260228442b3c5e8f77b2fe11954c59a279705ffe71281349797ce986067",
    ),
    (
        "srgb8_to_adobe16.tif 96x64 export 8-bit",
        "17433e4fbe2339c027449add502d8c8dd4d6e5fd5aace83429a3fdd5527f460e",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 tiles sRGB",
        "005179ccc8123d3f311c86b60c40c0da2aa38f9acf301ab89754b8ebd1a423f2",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 tiles Display P3",
        "148f2b405f5e362a58beb8a740f0b66dcea367593d84cf867457838031b1bcd9",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 preview",
        "b2ed73f7ff2a3c83baea38840e4933916a92e57003b6f2c198f1fd73073a18ea",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 export 16-bit",
        "7efa6d86a0a57de737a130ef1845cad5dabb0a8d7bf4579aefb7cad29f1a7d99",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 export 8-bit",
        "556f4fd86e312d084ae4911eb56799ad39b454f71ceac0cb4285f4e8ef4d357d",
    ),
    (
        "adobe16_cw_resized.tif 96x64 tiles sRGB",
        "e21067088aed3530b2ac42ef3b00129b7ef6025b03ac074de0426de7d76ff31b",
    ),
    (
        "adobe16_cw_resized.tif 96x64 tiles Display P3",
        "3d4df8452a33d4b26f3b0432118ee304841365b28ac23a59592f8ad470e6f738",
    ),
    (
        "adobe16_cw_resized.tif 96x64 preview",
        "49a1685ba647f96df6dba5d98a990e9a6a7a0b37a7c486bbc98b05410cdb304d",
    ),
    (
        "adobe16_cw_resized.tif 96x64 export 16-bit",
        "b476c4e85ee3d5c5f1f9677443df137d3c03b9fb0d8710377aa1d14d9db3afdc",
    ),
    (
        "adobe16_cw_resized.tif 96x64 export 8-bit",
        "64c3ef1bde239b7edd1c2ab945008b8d13191a39bc6825bf984422c891aca269",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 tiles sRGB",
        "0d915e4c11e08d8fce289efd472875920ec26df7c9fb9fca2a4a2e7c14d9ddeb",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 tiles Display P3",
        "86737a224508b9f59c7e80bec7aab607b5f28d9d60123b695a1d08fe91e15960",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 preview",
        "605e42819c591a1990182e50b04e237db7f3fd28406cee78e3e952418ad7934a",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 export 16-bit",
        "a46e8b00cbeba7615f084af832f1730d0fac135db4de36854b268196080ea713",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 export 8-bit",
        "e914aa961b3b56fb08b9b188fedd2a9bb5b8ae01ea5b92a93b15e8122841f47c",
    ),
    (
        "gray8_untagged.tif 96x64 tiles sRGB",
        "42cace4e85253abe3ee0bdc7ab8ed3fe034ccc71836a13bca3e39df93cbf43f8",
    ),
    (
        "gray8_untagged.tif 96x64 tiles Display P3",
        "0e837edb06fd5fa205a9185814893605f5427676fb6e3132fdcf354ec37e22c8",
    ),
    (
        "gray8_untagged.tif 96x64 preview",
        "a17b9b053d17fc48476bbae03ec192f7a7b8a44225825aa51756584ecc88a595",
    ),
    (
        "gray8_untagged.tif 96x64 export 16-bit",
        "2f98238e9b1dee9157a5ffc8a661e10ae29dd5e1996a80725fda6bf5139d4931",
    ),
    (
        "gray8_untagged.tif 96x64 export 8-bit",
        "3a50c19581c9f8aaa9ac0d65b0495579c39485037c55edd38d1f3ce6791d1580",
    ),
    (
        "gray8_untagged.tif 1200x800 tiles sRGB",
        "950e002596a3a1616cdfea89d4caa98033cf0efca659cc14182426af244c7169",
    ),
    (
        "gray8_untagged.tif 1200x800 tiles Display P3",
        "2ea26a603807bb149ee27bfcfccb38af150f60ab61700fede066b4cb1c2e9370",
    ),
    (
        "gray8_untagged.tif 1200x800 preview",
        "aacd518d36e4a0ba347c9bc283164618d2e9d90867311ea7d6b85069a3ce0880",
    ),
    (
        "gray8_untagged.tif 1200x800 export 16-bit",
        "3feeb83c802bdea100f05fae8e65cb11234a64d8765f03a4594de86c69f30c30",
    ),
    (
        "gray8_untagged.tif 1200x800 export 8-bit",
        "9939111e20fc4adaedd0c1763bac93685656f13444ea4ec128ee7403c8bbf176",
    ),
];

/// No other system is built for.
#[cfg(not(any(target_os = "macos", windows)))]
const IDENTITY_HASHES: &[(&str, &str)] = &[];

/// The three stage 1 golden documents.
fn stage_1_cases() -> [Case; 3] {
    [
        Case {
            golden: "srgb8_to_adobe16.tif",
            depth: Depth::U8,
            chan: Chan::Rgb,
            icc: Some(IccProfile::srgb()),
            quarter_turns: 0,
            size: ExportSize::Original,
            profile: OutputProfile::AdobeRgb,
            notice: None,
            tone: Tone::default(),
            negative: None,
        },
        Case {
            golden: "adobe16_cw_resized.tif",
            depth: Depth::U16,
            chan: Chan::Rgb,
            icc: Some(IccProfile::adobe_rgb()),
            quarter_turns: 1,
            size: ExportSize::LongEdgePx(72),
            profile: OutputProfile::Source,
            notice: None,
            tone: Tone::default(),
            negative: None,
        },
        Case {
            golden: "gray8_untagged.tif",
            depth: Depth::U8,
            chan: Chan::Gray,
            icc: None,
            quarter_turns: 0,
            size: ExportSize::Original,
            profile: OutputProfile::Source,
            notice: Some(Notice::AssumedGrayGamma22),
            tone: Tone::default(),
            negative: None,
        },
    ]
}

/// A tone with every group switched off, each holding settings that would
/// change the picture if it were on.
fn every_group_off() -> Tone {
    let mut tone = Tone::default();
    tone.balance.on = false;
    tone.balance.temperature = 40.0;
    tone.balance.tint = -25.0;
    tone.levels.on = false;
    tone.levels.master.gamma = 1.6;
    tone.levels.red.in_black = 0.1;
    tone.curves.on = false;
    tone.curves.master.points = vec![[0.0, 0.0], [0.4, 0.55], [1.0, 1.0]];
    tone.saturation.on = false;
    tone.saturation.saturation = 30.0;
    tone.saturation.vibrance = -20.0;
    tone.bw.on = false;
    tone.bw.red = 80.0;
    tone.bw.green = 10.0;
    tone.bw.blue = 10.0;
    tone.toning.on = false;
    tone.toning.split = true;
    tone.toning.highlights.hue = 35.0;
    tone.toning.highlights.strength = 60.0;
    tone.toning.shadows.hue = 210.0;
    tone.toning.shadows.strength = 40.0;
    tone
}

fn hash_of(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Every output of `case`'s document, with `tone`, on a `width` × `height`
/// scan: each display tile at each level in sRGB and in Display P3, the
/// 16-bit and the 8-bit TIFF export (the whole file), and the stored
/// preview. One (label, hash) per output.
fn identity_outputs(
    case: &Case,
    (width, height): (u32, u32),
    tone: &Tone,
) -> Vec<(String, String)> {
    let dir = tempfile::tempdir().unwrap();
    let page = PageSpec {
        strips: Strips::Rows(16),
        icc: case.icc.as_ref().map(|p| p.bytes().to_vec()),
        dpi: Some(300.0),
        ..PageSpec::new(width, height, case.depth, case.chan)
    };
    let path = write_file(dir.path(), "scan.tif", &write_tiff(&[page], Endian::Little));
    let mem = ScanMemory::new(256 * MIB);
    let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
    let channels = match case.chan {
        Chan::Gray => Channels::Gray,
        Chan::Rgb => Channels::Rgb,
    };
    let doc = EditDoc {
        film: classify(&scan.meta, channels, None),
        input_profile: InputProfileChoice::Auto,
        geometry: Geometry {
            quarter_turns: case.quarter_turns,
            ..Default::default()
        },
        tone: tone.clone(),
        conversion: None,
    };
    let label = |what: &str| format!("{} {width}x{height} {what}", case.golden);
    let mut out = Vec::new();

    // Display tiles, every level, two screens.
    let renderer = Renderer::new(scan.clone(), Arc::new(TileCache::new(64 * MIB)));
    for (screen, display) in [
        ("sRGB", IccProfile::srgb()),
        ("Display P3", IccProfile::display_p3()),
    ] {
        let mut hasher = blake3::Hasher::new();
        for level in 0..scan.level_count() {
            let (w, h) = renderer.output_size(&doc, level);
            for id in renderer.tiles_in(&doc, level, 0, 0, w, h) {
                let tile = renderer.display_tile(&doc, id, &display).unwrap();
                hasher.update(&[id.level]);
                hasher.update(&id.tx.to_le_bytes());
                hasher.update(&id.ty.to_le_bytes());
                hasher.update(&tile.width.to_le_bytes());
                hasher.update(&tile.height.to_le_bytes());
                hasher.update(&tile.rgba);
            }
        }
        out.push((
            label(&format!("tiles {screen}")),
            hasher.finalize().to_hex().to_string(),
        ));
    }

    // The stored preview, from the smallest level.
    let (input, _) = renderer.effective_input_profile(&doc).unwrap();
    let (pw, ph, rgb) = render_preview(
        &scan.smallest_level(),
        scan.smallest_level_at(),
        &input,
        &doc,
        &Develop::build(&doc, scan.smallest_level().channels),
        256,
    )
    .unwrap();
    let mut preview = Vec::new();
    preview.extend_from_slice(&pw.to_le_bytes());
    preview.extend_from_slice(&ph.to_le_bytes());
    preview.extend_from_slice(&rgb);
    out.push((label("preview"), hash_of(&preview)));
    drop(renderer);

    // The exports, from level 0 alone, as the app makes them.
    let level0 = scan.level0_only();
    let exporter = Renderer::new(level0.clone(), Arc::new(TileCache::new(16 * MIB)));
    for sixteen_bit in [true, false] {
        let spec = ExportSpec {
            format: ExportFormat::Tiff {
                sixteen_bit,
                lzw: true,
            },
            size: case.size.clone(),
            profile: case.profile.clone(),
        };
        let dest = dir.path().join(format!("out{sixteen_bit}.tif"));
        let cancel = AtomicBool::new(false);
        export(
            &exporter,
            &level0,
            &doc,
            &spec,
            None,
            &dest,
            Destination::Absent,
            &mem,
            &progress(&cancel),
        )
        .unwrap();
        let bits = if sixteen_bit { 16 } else { 8 };
        out.push((
            label(&format!("export {bits}-bit")),
            hash_of(&fs::read(&dest).unwrap()),
        ));
    }
    out
}

/// A tone with every group switched off gives every stage 1 output exactly
/// as the default tone does. Needs no recorded hashes, so it runs on every
/// system.
#[test]
fn every_tone_group_off_gives_what_the_default_gives() {
    for case in &stage_1_cases() {
        for size in IDENTITY_SIZES {
            let default = identity_outputs(case, size, &Tone::default());
            let off = identity_outputs(case, size, &every_group_off());
            assert_eq!(default, off, "{}: every group off", case.golden);
        }
    }
}

/// A document whose tone does nothing gives every stage 1 output exactly
/// as stage 1 did (plan, "Identity is free"; Review Focus 6): the default
/// tone here, and so, by the test above, a tone with every group switched
/// off. The hashes are this system's, recorded before Task 8 (the display
/// tiles' re-baselined for the fast display path in Task 9).
#[test]
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    ignore = "this system's identity hashes are not recorded yet: see the stage 2 handover"
)]
fn identity_tone_leaves_every_stage_1_output_alone() {
    let printing = std::env::var_os("PE_PRINT_IDENTITY_HASHES").is_some_and(|v| v == "1");
    let mut have = Vec::new();
    for case in &stage_1_cases() {
        for size in IDENTITY_SIZES {
            have.extend(identity_outputs(case, size, &Tone::default()));
        }
    }
    if printing {
        for (label, hash) in &have {
            println!("    ({label:?}, {hash:?}),");
        }
    }
    if IDENTITY_HASHES.is_empty() {
        assert!(
            printing,
            "no identity hashes are recorded for this system: see the stage 2 handover"
        );
        return;
    }
    assert_eq!(have.len(), IDENTITY_HASHES.len(), "outputs checked");
    for ((label, hash), (want_label, want)) in have.iter().zip(IDENTITY_HASHES) {
        assert_eq!(label, want_label);
        assert_eq!(hash, want, "{label} changed");
    }
}

// ------------------------------- the fast display path (stage 2, Task 9)

/// Display tiles with the fast display path on and off (plan, Task 9 step
/// 4.2; S2-M5): for the three stage 1 documents and the two tone ones,
/// on each screen the fast path takes, every 8-bit value is within 1 of
/// the Little CMS path's; on a screen it refuses, the tiles are the same
/// byte for byte. (The ramp either side of every rounding threshold is in
/// pe-color's `tests/fast_display.rs`.)
#[test]
fn fast_display_tiles_are_within_one_step() {
    use pe_color::test_profiles;
    use pe_engine::ScreenPath;
    let cases = [
        stage_1_cases()[0].clone(),
        stage_1_cases()[1].clone(),
        stage_1_cases()[2].clone(),
        tone_colour_case(),
        tone_bw_toned_case(),
    ];
    let screens = [
        ("sRGB", IccProfile::srgb(), true),
        ("Display P3", IccProfile::display_p3(), true),
        ("calibrator", test_profiles::calibrator(), true),
        (
            "sampled sRGB curves",
            test_profiles::sampled_srgb_curves(),
            true,
        ),
        ("lifted black", test_profiles::lifted_black(), false),
        ("lookup tables", test_profiles::with_lookup_tables(), false),
    ];
    for case in &cases {
        let dir = tempfile::tempdir().unwrap();
        let (scan, doc) = case_scan(case, (1200, 800), dir.path());
        let renderer = Renderer::new(scan.clone(), Arc::new(TileCache::new(64 * MIB)));
        for (screen, display, fast) in &screens {
            let what = format!("{} on {screen}", case.golden);
            let (mut values, mut moved) = (0usize, 0usize);
            for level in 0..scan.level_count() {
                let (w, h) = renderer.output_size(&doc, level);
                for id in renderer.tiles_in(&doc, level, 0, 0, w, h) {
                    renderer.use_fast_display(true);
                    let (a, path) = renderer.display_tile_and_path(&doc, id, display).unwrap();
                    renderer.use_fast_display(false);
                    let b = renderer.display_tile(&doc, id, display).unwrap();
                    assert_eq!(matches!(path, ScreenPath::Fast), *fast, "{what}: {path:?}");
                    if !fast {
                        assert_eq!(a, b, "{what}: {id:?} differs on a refused screen");
                        continue;
                    }
                    assert_eq!((a.width, a.height), (b.width, b.height));
                    for (x, y) in a.rgba.iter().zip(&b.rgba) {
                        assert!(x.abs_diff(*y) <= 1, "{what}: {id:?}: {x} against {y}");
                        values += 1;
                        moved += usize::from(x != y);
                    }
                }
            }
            if *fast {
                println!("{what}: {moved} of {values} values one step apart");
            }
        }
    }
}

/// The case's scan at `width` × `height`, written in `dir`, and its
/// document.
fn case_scan(case: &Case, (width, height): (u32, u32), dir: &Path) -> (pe_engine::Scan, EditDoc) {
    let page = PageSpec {
        strips: Strips::Rows(16),
        icc: case.icc.as_ref().map(|p| p.bytes().to_vec()),
        dpi: Some(300.0),
        ..PageSpec::new(width, height, case.depth, case.chan)
    };
    let path = write_file(dir, "scan.tif", &write_tiff(&[page], Endian::Little));
    let mem = ScanMemory::new(256 * MIB);
    let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
    let channels = match case.chan {
        Chan::Gray => Channels::Gray,
        Chan::Rgb => Channels::Rgb,
    };
    let doc = EditDoc {
        film: classify(&scan.meta, channels, None),
        input_profile: InputProfileChoice::Auto,
        geometry: Geometry {
            quarter_turns: case.quarter_turns,
            ..Default::default()
        },
        tone: case.tone.clone(),
        conversion: None,
    };
    (scan, doc)
}
