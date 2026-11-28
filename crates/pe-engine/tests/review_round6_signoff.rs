#![allow(clippy::unwrap_used)]
mod common;
use common::{MIB, load, progress, write_file};
use pe_color::IccProfile;
use pe_engine::{
    Destination, EditDoc, ExportFormat, ExportHooks, ExportSize, ExportSpec, Linearizer,
    OutputProfile, Renderer, ScanMemory, TileCache, export_hooked,
};
use pe_testkit::{Chan, Depth, Endian, PageSpec, write_tiff};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[test]
fn an_original_arriving_after_the_last_check_is_not_destroyed_at_commit() {
    let dir = tempfile::tempdir().unwrap();
    let page = PageSpec {
        icc: Some(IccProfile::srgb().bytes().to_vec()),
        ..PageSpec::new(40, 30, Depth::U8, Chan::Rgb)
    };
    let original = write_tiff(&[page], Endian::Little);
    let path = write_file(dir.path(), "scan.tif", &original);
    let mem = ScanMemory::new(64 * MIB);
    let scan = load(&path, &mem, &Linearizer::identity())
        .unwrap()
        .level0_only();
    let renderer = Renderer::new(scan.clone(), Arc::new(TileCache::new(8 * MIB)));
    // The response deliberately permits this: moved scans can still export
    // elsewhere, from their in-memory pixels. The old path is now absent.
    let moved = dir.path().join("moved-original.tif");
    fs::rename(&path, &moved).unwrap();
    let dest = dir.path().join("export.tif");
    // A concurrent filesystem operation lands just after the final identity
    // check. This uses the existing hook, with no sleeps or probabilistic race.
    let arrives = || fs::rename(&moved, &dest).unwrap();
    let hooks = ExportHooks {
        after_second_check: Some(&arrives),
        ..ExportHooks::default()
    };
    let spec = ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: true,
        },
        size: ExportSize::Original,
        profile: OutputProfile::Srgb,
    };
    let cancel = AtomicBool::new(false);
    let result = export_hooked(
        &renderer,
        &scan,
        &EditDoc::default(),
        &spec,
        None,
        &dest,
        Destination::Absent,
        &mem,
        &progress(&cancel),
        &hooks,
    );
    eprintln!("Commit after the original arrived returned: {result:?}");
    assert!(
        fs::read(&dest).unwrap() == original,
        "The final rename destroyed the original that arrived after the check"
    );
}
