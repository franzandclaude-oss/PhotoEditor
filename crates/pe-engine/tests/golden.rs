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
    Linearizer, Notice, OutputProfile, Renderer, ScanMemory, TileCache, classify, export,
    resolve_input_profile,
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
