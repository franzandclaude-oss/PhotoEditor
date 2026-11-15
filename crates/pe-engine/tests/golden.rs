//! Golden renders (design 12.1.2; plan, Task 17 step 0).
//!
//! Three small generated scans go through `export` with fixed documents,
//! and each result is compared with a 16-bit TIFF committed in
//! `tests/golden/`, allowing ±2 of 65535 per sample. The same committed
//! files must pass on macOS and Windows: that is the check that the two
//! computers render alike.
//!
//! The golden files are only ever replaced on purpose, by a reviewed
//! commit:
//!
//! ```text
//! PE_REGEN_GOLDEN=1 cargo test -p pe-engine --test golden
//! ```
//!
//! Without that variable this test never writes into `tests/golden/`.

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, load, progress, write_file};
use pe_color::IccProfile;
use pe_engine::{
    Destination, EditDoc, ExportFormat, ExportSize, ExportSpec, Geometry, InputProfileChoice,
    Linearizer, Notice, OutputProfile, Renderer, ScanMemory, TileCache, Tone, classify, export,
    render_preview, resolve_input_profile,
};
use pe_io::{Channels, SampleDepth, Samples, TiffSource};
use pe_testkit::{Chan, Depth, Endian, PageSpec, Strips, write_tiff};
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

fn regenerating() -> bool {
    std::env::var_os("PE_REGEN_GOLDEN").is_some_and(|v| v == "1")
}

/// One golden case: the scan it starts from, what is done to it, and the
/// file it must match.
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
}

/// Exports the case's scan and returns the exported file. The folder lives
/// as long as the value.
fn render(case: &Case) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let page = PageSpec {
        strips: Strips::Rows(16),
        icc: case.icc.as_ref().map(|p| p.bytes().to_vec()),
        dpi: Some(300.0),
        ..PageSpec::new(WIDTH, HEIGHT, case.depth, case.chan)
    };
    let path = write_file(dir.path(), "scan.tif", &write_tiff(&[page], Endian::Little));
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
        },
        ..EditDoc::default()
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
    let (_dir, out) = render(case);
    let golden = golden_dir().join(case.golden);
    if regenerating() {
        fs::create_dir_all(golden_dir()).unwrap();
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
    check(&Case {
        golden: "srgb8_to_adobe16.tif",
        depth: Depth::U8,
        chan: Chan::Rgb,
        icc: Some(IccProfile::srgb()),
        quarter_turns: 0,
        size: ExportSize::Original,
        profile: OutputProfile::AdobeRgb,
        notice: None,
    });
}

#[test]
fn golden_adobe_16bit_turned_and_resized() {
    check(&Case {
        golden: "adobe16_cw_resized.tif",
        depth: Depth::U16,
        chan: Chan::Rgb,
        icc: Some(IccProfile::adobe_rgb()),
        quarter_turns: 1,
        size: ExportSize::LongEdgePx(72),
        profile: OutputProfile::Source,
        notice: None,
    });
}

#[test]
fn golden_untagged_gray_8bit() {
    check(&Case {
        golden: "gray8_untagged.tif",
        depth: Depth::U8,
        chan: Chan::Gray,
        icc: None,
        quarter_turns: 0,
        size: ExportSize::Original,
        profile: OutputProfile::Source,
        notice: Some(Notice::AssumedGrayGamma22),
    });
}

// ------------------------------------- identity (stage 2, Task 8, step 1)

/// Scan sizes the identity check runs each golden document at: the golden
/// size, and one large enough for several tiles and reduced levels.
const IDENTITY_SIZES: [(u32, u32); 2] = [(WIDTH, HEIGHT), (1200, 800)];

/// What every stage 1 output gave, by the code before stage 2's Task 8,
/// on this system: one BLAKE3 hash per (document, scan size, output).
/// Printed by `PE_PRINT_IDENTITY_HASHES=1` (R-C12: one table per system,
/// each recorded from the same unchanged code).
#[cfg(target_os = "macos")]
const IDENTITY_HASHES: &[(&str, &str)] = &[
    (
        "srgb8_to_adobe16.tif 96x64 tiles sRGB",
        "a6576405140d1eb834a76148b9b5efb4adf83aabebde1d1c313c3486a2fcd07f",
    ),
    (
        "srgb8_to_adobe16.tif 96x64 tiles Display P3",
        "b2976cb1935165255ee1eff3f69287d8ca9a87d44cc0a8a420ccea88ec0ae32e",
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
        "078ba8b6c875e9bc4ab9de91bd75dea3f65c25d59c8d7efcfbc407d9dba63c86",
    ),
    (
        "srgb8_to_adobe16.tif 1200x800 tiles Display P3",
        "3eb3df8f24e4eb0ce3a913820e163db2dc69bd47e5f34aa74dbfc8df350e32ff",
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
        "74632b86ece8b3e68708048a17d955501b2338746ad441d97604092d524733f7",
    ),
    (
        "adobe16_cw_resized.tif 96x64 tiles Display P3",
        "e3f8c463fd6220dfa294f7a96022d398c78c0dd56af306d1f2fdf610a1b03bc2",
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
        "c1e75b5e302b18b8b373e87af9bce1719bc1a58d748a2dc85c6144e7b2db2473",
    ),
    (
        "adobe16_cw_resized.tif 1200x800 tiles Display P3",
        "80ee04b6c671212dac6844b494c4c489cf0f7b53fd16577a5df5af95b25ab163",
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
        "a0ea18e51129b32c31d8b7921f4fadb1f184a203c4714475d18ff238451cd2a5",
    ),
    (
        "gray8_untagged.tif 96x64 tiles Display P3",
        "7f4cb9d27d07ff03ce0ee41a6a0101d5da0929ce869567263bbc70cfd0ec7daf",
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
        "d1a167ddeb7c9cda2ddd64edfb9a95374d5aa939d86ed412a15c32b1a8918017",
    ),
    (
        "gray8_untagged.tif 1200x800 tiles Display P3",
        "9b6ce7f793e65306b57e76a60fcdf1c5a77ab731a8db17f36ca70da08c17b09e",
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

/// Not recorded yet on this system: see the stage 2 handover.
#[cfg(not(target_os = "macos"))]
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
        },
        tone: tone.clone(),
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
    let (pw, ph, rgb) = render_preview(&scan.smallest_level(), &input, &doc, 256).unwrap();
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

/// A document whose tone does nothing gives every stage 1 output exactly
/// as stage 1 did (plan, "Identity is free"; Review Focus 6): the default
/// tone, and a tone with every group switched off.
#[test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "this system's identity hashes are not recorded yet: see the stage 2 handover"
)]
fn identity_tone_leaves_every_stage_1_output_alone() {
    let printing = std::env::var_os("PE_PRINT_IDENTITY_HASHES").is_some_and(|v| v == "1");
    let mut have = Vec::new();
    for case in &stage_1_cases() {
        for size in IDENTITY_SIZES {
            let default = identity_outputs(case, size, &Tone::default());
            let off = identity_outputs(case, size, &every_group_off());
            assert_eq!(default, off, "{}: every group off", case.golden);
            have.extend(default);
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
