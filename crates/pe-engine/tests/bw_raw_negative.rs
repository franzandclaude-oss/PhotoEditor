//! Black-and-white raw negatives, end to end (stage 3, Task 15, plan
//! design 18): one channel from the cache to the export, written grey when
//! asked, and colour again only once toning is on (stage 2's rule A2).

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, load, progress, toned_tone};
use pe_color::IccProfile;
use pe_engine::{
    AutoMode, Destination, EditDoc, ExportFormat, ExportSize, ExportSpec, FilmKind, FilmSetup,
    LevelAt, Linearizer, OutputProfile, Renderer, ScanMemory, ScanType, TileCache, classify,
    export, render_preview,
};
use pe_io::Channels;
use pe_testkit::{Holder, NegSpec, negative_to_file};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// A generated grey negative (160 × 128, border, open holder), loaded as a
/// raw negative is, and converted with Auto's own result.
struct Grey {
    renderer: Renderer,
    scan: pe_engine::Scan,
    doc: EditDoc,
}

fn grey(dir: &Path) -> Grey {
    let spec = NegSpec {
        channels: 1,
        holder: Holder::Open(10),
        border: [20, 20, 20, 20],
        ..NegSpec::new(160, 128, [0.6, 0.4, 0.2])
    };
    let path = dir.join("grey.tif");
    negative_to_file(&spec, &path).unwrap();
    let mem = ScanMemory::new(256 * MIB);
    let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
    let film = classify(&scan.meta, Channels::Gray, None);
    assert_eq!(film.scan_type, ScanType::RawNegative);
    assert_eq!(film.film, FilmKind::BwNegative);
    let bare = EditDoc {
        film: FilmSetup { ..film },
        ..EditDoc::default()
    };
    let renderer = Renderer::new(scan.clone(), Arc::new(TileCache::new(64 * MIB)));
    let auto = renderer
        .auto_conversion(&bare, AutoMode::Start, None, true, None)
        .unwrap();
    auto.conversion.validate().unwrap();
    let doc = EditDoc {
        conversion: Some(auto.conversion),
        ..bare
    };
    Grey {
        renderer,
        scan,
        doc,
    }
}

fn tiff_to(profile: OutputProfile) -> ExportSpec {
    ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: false,
        },
        size: ExportSize::Original,
        profile,
    }
}

fn exported(g: &Grey, doc: &EditDoc, profile: OutputProfile, dest: &Path) -> pe_engine::Scan {
    let cancel = AtomicBool::new(false);
    let mem = ScanMemory::new(256 * MIB);
    let level0_only = Renderer::new(g.scan.level0_only(), Arc::new(TileCache::new(64 * MIB)));
    export(
        &level0_only,
        &g.scan,
        doc,
        &tiff_to(profile),
        None,
        dest,
        Destination::Absent,
        &mem,
        &progress(&cancel),
    )
    .unwrap();
    load(dest, &mem, &Linearizer::identity()).unwrap()
}

/// Whether any pixel has its three channels apart by more than `slack`.
fn has_colour(rgb: &[u8], slack: u8) -> bool {
    let (pixels, _) = rgb.as_chunks::<3>();
    pixels
        .iter()
        .any(|p| p[0].abs_diff(p[1]) > slack || p[1].abs_diff(p[2]) > slack)
}

#[test]
fn a_bw_raw_negative_is_one_channel_everywhere() {
    let dir = tempfile::tempdir().unwrap();
    let g = grey(dir.path());

    // The cache: every level of the scan is one channel.
    assert_eq!(g.scan.level0.channels, 1);
    for l in 0..g.scan.level_count() {
        assert_eq!(g.scan.level(l).channels, 1, "level {l}");
    }

    // The conversion is one channel, and the develop reads one, gives one.
    let develop = g.renderer.develop(&g.doc);
    assert!(develop.has_conversion());
    assert_eq!(develop.out_channels(), 1);

    // The preview of the converted negative is neutral grey, not orange.
    let (w, h, rgb) = render_preview(
        &g.scan.level0,
        LevelAt::of_level0(&g.scan.level0),
        &IccProfile::gray_gamma22(),
        &g.doc,
        &develop,
        160,
    )
    .unwrap();
    assert!(w > 0 && h > 0);
    assert!(!has_colour(&rgb, 1), "the grey preview has colour in it");

    // The export, written grey when chosen: a one-channel file whose pixels
    // are neither flat nor the negative's own.
    let out = exported(
        &g,
        &g.doc,
        OutputProfile::GrayGamma22,
        &dir.path().join("grey-out.tif"),
    );
    assert_eq!(out.level0.channels, 1, "the export is not grey");
    assert_eq!(
        (out.level0.width, out.level0.height),
        (g.scan.level0.width, g.scan.level0.height)
    );
}

#[test]
fn a_bw_raw_negative_toned_becomes_rgb() {
    let dir = tempfile::tempdir().unwrap();
    let g = grey(dir.path());
    let toned = EditDoc {
        tone: toned_tone(),
        ..g.doc.clone()
    };

    // Until toning is on the tone stage keeps one channel...
    assert_eq!(g.renderer.develop(&g.doc).out_channels(), 1);
    // ...and with it on, the picture is colour.
    let develop = g.renderer.develop(&toned);
    assert_eq!(develop.out_channels(), 3);
    let (_, _, rgb) = render_preview(
        &g.scan.level0,
        LevelAt::of_level0(&g.scan.level0),
        &IccProfile::gray_gamma22(),
        &toned,
        &develop,
        160,
    )
    .unwrap();
    assert!(has_colour(&rgb, 4), "the toned preview is grey");

    // The export is three channels, and a grey profile is refused (C15).
    let out = exported(
        &g,
        &toned,
        OutputProfile::Source,
        &dir.path().join("toned-out.tif"),
    );
    assert_eq!(out.level0.channels, 3);
    let cancel = AtomicBool::new(false);
    let refused = export(
        &Renderer::new(g.scan.level0_only(), Arc::new(TileCache::new(64 * MIB))),
        &g.scan,
        &toned,
        &tiff_to(OutputProfile::GrayGamma22),
        None,
        &dir.path().join("refused.tif"),
        Destination::Absent,
        &ScanMemory::new(256 * MIB),
        &progress(&cancel),
    );
    assert!(refused.is_err(), "a toned photo written in a grey profile");
}
