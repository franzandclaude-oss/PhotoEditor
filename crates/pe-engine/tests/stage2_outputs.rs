//! Every stage 2 output, hashed, against the hashes recorded from the stage 2
//! code (stage 3, Task 5, step 0): a scan that is not a raw negative must
//! come out of the stage 3 code byte for byte as it did out of stage 2's.
//!
//! The recorder began on the branch `stage-2-baseline-hashes` (cut from
//! `71d216e`); this is its test form. To print this system's hashes:
//!
//! ```text
//! PE_STAGE2_HASHES_OUT=/path/out.txt cargo test [--release] -p pe-engine --test stage2_outputs
//! ```

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, bw_tone, colour_tone, load, progress, toned_tone, write_file};
use pe_color::IccProfile;
use pe_engine::{
    Destination, Develop, EditDoc, ExportFormat, ExportSize, ExportSpec, Geometry,
    InputProfileChoice, Levels, Linearizer, OutputProfile, Renderer, ScanMemory, TileCache, Tone,
    classify, export, render_preview,
};
use pe_engine::{FilmKind, FilmSetup, ScanType};
use pe_io::Channels;
use pe_testkit::{Chan, Depth, Endian, PageSpec, Strips, hdri_raw, write_tiff};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const WIDTH: u32 = 96;
const HEIGHT: u32 = 64;
/// The golden size, and one large enough for several tiles and levels.
const SIZES: [(u32, u32); 2] = [(WIDTH, HEIGHT), (1200, 800)];

#[derive(Clone)]
enum Source {
    Page {
        depth: Depth,
        chan: Chan,
        icc: Option<IccProfile>,
    },
    /// `pe_testkit::hdri_raw`, taken as a slide (a raw positive).
    HdriRaw,
}

#[derive(Clone)]
struct Case {
    name: &'static str,
    source: Source,
    quarter_turns: u8,
    size: ExportSize,
    profile: OutputProfile,
    tone: Tone,
}

fn page(depth: Depth, chan: Chan, icc: Option<IccProfile>) -> Source {
    Source::Page { depth, chan, icc }
}

/// golden.rs's three stage 1 documents.
fn stage_1_cases() -> [Case; 3] {
    [
        Case {
            name: "srgb8_to_adobe16",
            source: page(Depth::U8, Chan::Rgb, Some(IccProfile::srgb())),
            quarter_turns: 0,
            size: ExportSize::Original,
            profile: OutputProfile::AdobeRgb,
            tone: Tone::default(),
        },
        Case {
            name: "adobe16_cw_resized",
            source: page(Depth::U16, Chan::Rgb, Some(IccProfile::adobe_rgb())),
            quarter_turns: 1,
            size: ExportSize::LongEdgePx(72),
            profile: OutputProfile::Source,
            tone: Tone::default(),
        },
        Case {
            name: "gray8_untagged",
            source: page(Depth::U8, Chan::Gray, None),
            quarter_turns: 0,
            size: ExportSize::Original,
            profile: OutputProfile::Source,
            tone: Tone::default(),
        },
    ]
}

fn cases() -> Vec<Case> {
    let [developed8, developed16, grey] = stage_1_cases();
    // golden.rs's two stage 2 tone cases.
    let tone_colour = Case {
        name: "tone_colour",
        tone: colour_tone(),
        ..developed8.clone()
    };
    let mut bw_toned = toned_tone();
    bw_toned.levels = Levels::default();
    let tone_bw_toned = Case {
        name: "tone_bw_toned",
        tone: bw_toned,
        ..developed16.clone()
    };
    vec![
        Case {
            name: "raw_positive_hdri",
            source: Source::HdriRaw,
            quarter_turns: 0,
            size: ExportSize::Original,
            profile: OutputProfile::Source,
            tone: Tone::default(),
        },
        // Extra, beyond golden.rs: tones on the raw positive and on grey.
        Case {
            name: "raw_positive_hdri_tone_colour",
            source: Source::HdriRaw,
            quarter_turns: 0,
            size: ExportSize::Original,
            profile: OutputProfile::Source,
            tone: colour_tone(),
        },
        Case {
            name: "gray8_tone_toned",
            tone: toned_tone(),
            ..grey.clone()
        },
        Case {
            name: "developed8_tone_bw",
            tone: bw_tone(),
            ..developed8.clone()
        },
        developed8,
        developed16,
        grey,
        tone_colour,
        tone_bw_toned,
    ]
}

fn hash_of(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn hash_counts(h: &pe_engine::Histogram) -> String {
    let mut bytes = Vec::new();
    for bins in [&h.red, &h.green, &h.blue, &h.luma] {
        for n in bins {
            bytes.extend_from_slice(&n.to_le_bytes());
        }
    }
    bytes.extend_from_slice(&h.pixels.to_le_bytes());
    bytes.extend_from_slice(&h.clipped_shadows.to_le_bytes());
    bytes.extend_from_slice(&h.clipped_highlights.to_le_bytes());
    hash_of(&bytes)
}

fn outputs(case: &Case, (width, height): (u32, u32)) -> Vec<(String, String)> {
    let dir = tempfile::tempdir().unwrap();
    let (bytes, channels) = match &case.source {
        Source::Page { depth, chan, icc } => {
            let page = PageSpec {
                strips: Strips::Rows(16),
                icc: icc.as_ref().map(|p| p.bytes().to_vec()),
                dpi: Some(300.0),
                ..PageSpec::new(width, height, *depth, *chan)
            };
            let channels = match chan {
                Chan::Gray => Channels::Gray,
                Chan::Rgb => Channels::Rgb,
            };
            (write_tiff(&[page], Endian::Little), channels)
        }
        Source::HdriRaw => (hdri_raw(width, height), Channels::Rgb),
    };
    let path = write_file(dir.path(), "scan.tif", &bytes);
    let mem = ScanMemory::new(256 * MIB);
    let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
    // `hdri_raw` carries the negative flag, so it classifies as a raw
    // negative; here it is taken as a slide (a raw positive), as the plan
    // says: the path that stage 3 must leave alone.
    let film = match case.source {
        Source::HdriRaw => FilmSetup {
            scan_type: ScanType::RawPositive,
            film: FilmKind::Slide,
            ..FilmSetup::default()
        },
        Source::Page { .. } => classify(&scan.meta, channels, None),
    };
    let doc = EditDoc {
        film,
        input_profile: InputProfileChoice::Auto,
        geometry: Geometry {
            quarter_turns: case.quarter_turns,
            ..Geometry::default()
        },
        tone: case.tone.clone(),
        conversion: None,
    };
    let label = |what: &str| format!("{} {width}x{height} {what}", case.name);
    let mut out = Vec::new();

    // Display tiles: every tile of every level, per screen and per path
    // (the fast path, and Little CMS with the fast path switched off).
    // One hash per level; the tile address and size are in it.
    let renderer = Renderer::new(scan.clone(), Arc::new(TileCache::new(64 * MIB)));
    for (screen, display) in [
        ("sRGB", IccProfile::srgb()),
        ("Display P3", IccProfile::display_p3()),
    ] {
        for (path_name, fast) in [("fast", true), ("lcms", false)] {
            renderer.use_fast_display(fast);
            for level in 0..scan.level_count() {
                let mut hasher = blake3::Hasher::new();
                let (w, h) = renderer.output_size(&doc, level);
                let mut tiles = 0u32;
                for id in renderer.tiles_in(&doc, level, 0, 0, w, h) {
                    let tile = renderer.display_tile(&doc, id, &display).unwrap();
                    hasher.update(&[id.level]);
                    hasher.update(&id.tx.to_le_bytes());
                    hasher.update(&id.ty.to_le_bytes());
                    hasher.update(&tile.width.to_le_bytes());
                    hasher.update(&tile.height.to_le_bytes());
                    hasher.update(&tile.rgba);
                    tiles += 1;
                }
                out.push((
                    label(&format!(
                        "tiles {screen} {path_name} level {level} ({tiles} tiles)"
                    )),
                    hasher.finalize().to_hex().to_string(),
                ));
            }
        }
    }
    renderer.use_fast_display(true);

    // Histogram counts at every level: the picture, and the two inputs.
    for level in 0..scan.level_count() {
        let all = renderer.histograms(&doc, level).unwrap();
        out.push((
            label(&format!("histogram picture level {level}")),
            hash_counts(&all.picture),
        ));
        out.push((
            label(&format!("histogram levels_input level {level}")),
            hash_counts(&all.levels_input),
        ));
        out.push((
            label(&format!("histogram curves_input level {level}")),
            hash_counts(&all.curves_input),
        ));
        // `histogram` is its own entry point: it must agree.
        let alone = renderer.histogram(&doc, level).unwrap();
        assert_eq!(alone, all.picture);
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

/// The recorded hashes for this system, or `None` for a system with none.
fn recorded() -> Option<&'static str> {
    // Windows reads its file at run time (below): it comes from the PC
    // (handover, PC step 34).
    cfg!(target_os = "macos").then_some(include_str!("data/stage2_hashes_macos.txt"))
}

#[test]
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    ignore = "this system's stage 2 hashes are not recorded"
)]
fn no_conversion_leaves_every_stage_2_output_alone() {
    let mut lines = Vec::new();
    for case in &cases() {
        for size in SIZES {
            for (label, hash) in outputs(case, size) {
                lines.push((label, hash));
            }
        }
    }
    assert!(!lines.is_empty());
    if let Some(out) = std::env::var_os("PE_STAGE2_HASHES_OUT") {
        let os = if cfg!(target_os = "macos") {
            "macos"
        } else if cfg!(windows) {
            "windows"
        } else {
            "other"
        };
        let profile = if cfg!(debug_assertions) {
            "dev"
        } else {
            "release"
        };
        let mut text = format!(
            "# Stage 2 output hashes recorded from the stage 2 code, commit 71d216e\n# os: {os}; profile: {profile}\n# label<TAB>blake3 hash\n"
        );
        for (label, hash) in &lines {
            text.push_str(&format!("{label}\t{hash}\n"));
        }
        fs::write(out, text).unwrap();
    }

    let file = match std::env::consts::OS {
        "macos" => "stage2_hashes_macos.txt",
        "windows" => "stage2_hashes_windows.txt",
        _ => "",
    };
    let want_text = match recorded() {
        Some(text) => text.to_owned(),
        // Windows reads the file at run time, so a file that arrives from
        // the PC is picked up without editing this test.
        None if cfg!(windows) => {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/data")
                .join(file);
            fs::read_to_string(&path).unwrap_or_default()
        }
        None => String::new(),
    };
    let want: Vec<(&str, &str)> = want_text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.split_once('\t'))
        .collect();
    assert!(
        !want.is_empty(),
        "no stage 2 hashes are recorded for this system (tests/data/{file}): \
         see the stage 3 handover, PC step 34"
    );
    assert_eq!(lines.len(), want.len(), "outputs checked");
    for ((label, hash), (want_label, want_hash)) in lines.iter().zip(&want) {
        assert_eq!(label, want_label, "the outputs are in a different order");
        assert_eq!(hash, want_hash, "{label} changed");
    }
}
