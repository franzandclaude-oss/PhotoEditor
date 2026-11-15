#![allow(clippy::unwrap_used)]
mod common;
use common::{MIB, load, progress, write_file};
use pe_color::IccProfile;
use pe_engine::{
    Destination, EditDoc, ExportFormat, ExportSize, ExportSpec, Linearizer, OutputProfile,
    Renderer, ScanMemory, TileCache, export,
};
use pe_testkit::{Chan, Depth, Endian, PageSpec, write_tiff};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[test]
fn export_keeps_the_loaded_original_safe_after_it_is_renamed() {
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

    // While the photo is open, Finder/Explorer renames the original.
    // A replacement scan arrives under the old name.
    let moved_original = dir.path().join("renamed-original.tif");
    fs::rename(&path, &moved_original).unwrap();
    let replacement = write_tiff(
        &[PageSpec::new(17, 19, Depth::U8, Chan::Gray)],
        Endian::Little,
    );
    fs::write(&path, &replacement).unwrap();
    let spec = ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: true,
        },
        size: ExportSize::Original,
        profile: OutputProfile::Srgb,
    };
    let cancel = AtomicBool::new(false);
    let result = export(
        &renderer,
        &scan,
        &EditDoc::default(),
        &spec,
        None,
        &moved_original,
        Destination::Absent,
        &mem,
        &progress(&cancel),
    );
    eprintln!("Export targeting the loaded original after rename returned: {result:?}");
    assert_eq!(fs::read(&path).unwrap(), replacement);
    assert!(
        fs::read(&moved_original).unwrap() == original,
        "Export overwrote the actual loaded source; checking its old path protected a different file"
    );
}
