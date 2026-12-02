#![allow(clippy::unwrap_used)]
//! The generated negatives of `pe-testkit` (stage 3, Task 7) are read by the
//! engine as raw negatives, as SilverFast's are.

mod common;

use common::{MIB, load};
use pe_engine::{FilmKind, Linearizer, ScanMemory, ScanType, classify};
use pe_io::Channels;
use pe_testkit::{Holder, NegSpec, negative, negative_to_file};

#[test]
fn generated_negatives_load_and_classify_as_raw_negatives() {
    let dir = tempfile::tempdir().unwrap();
    let spec = NegSpec {
        holder: Holder::Open(10),
        border: [20, 20, 20, 20],
        bare: 1.0,
        ..NegSpec::new(160, 128, [0.6, 0.4, 0.2])
    };
    let rgb = common::write_file(dir.path(), "rgb.tif", &negative(&spec));
    let grey_spec = NegSpec {
        channels: 1,
        ..spec.clone()
    };
    let grey = dir.path().join("grey.tif");
    negative_to_file(&grey_spec, &grey).unwrap();
    for (path, channels, film) in [
        (rgb, Channels::Rgb, FilmKind::ColourNegative),
        (grey, Channels::Gray, FilmKind::BwNegative),
    ] {
        let mem = ScanMemory::new(256 * MIB);
        let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
        let setup = classify(&scan.meta, channels, None);
        assert_eq!(setup.scan_type, ScanType::RawNegative);
        assert_eq!(setup.film, film);
    }
}

/// A one-row negative (its one strip's offset and length sit in the IFD
/// entries themselves) reads back as the truth says.
#[test]
fn one_row_negatives_read_back_as_made() {
    let dir = tempfile::tempdir().unwrap();
    for (w, h) in [(1u32, 1u32), (7, 1)] {
        let spec = NegSpec {
            noise: 0.0,
            ..NegSpec::new(w, h, [0.6, 0.4, 0.2])
        };
        let truth = spec.truth();
        let path = dir.path().join(format!("{w}x{h}.tif"));
        negative_to_file(&spec, &path).unwrap();
        let mem = ScanMemory::new(256 * MIB);
        let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
        let pe_io::Samples::U16(samples) = &scan.level0.samples else {
            panic!("16-bit");
        };
        for x in 0..w {
            let at = x as usize * 3;
            assert_eq!(
                &samples[at..at + 3],
                &truth.counts_at(x, 0),
                "{w} x {h}: {x}"
            );
        }
    }
}

/// A generated negative with an infrared page loads with one of its own
/// size (stage 3, Task 16, S3-ENG-M2); without one it has none, and its
/// bytes are what they always were.
#[test]
fn a_generated_negative_can_carry_a_full_size_infrared_page() {
    let dir = tempfile::tempdir().unwrap();
    let plain = NegSpec {
        border: [10; 4],
        ..NegSpec::new(160, 128, [0.6, 0.4, 0.2])
    };
    let with_ir = NegSpec {
        ir: true,
        ..plain.clone()
    };
    let plain_bytes = negative(&plain);
    let ir_bytes = negative(&with_ir);
    assert_eq!(ir_bytes.len() as u64, with_ir.file_len());
    // The plain file is the infrared one's picture with no next page.
    assert!(ir_bytes.len() > plain_bytes.len() + 160 * 128 * 2);

    let mem = ScanMemory::new(256 * MIB);
    let scan = load(
        &common::write_file(dir.path(), "plain.tif", &plain_bytes),
        &mem,
        &Linearizer::identity(),
    )
    .unwrap();
    assert!(scan.ir.is_none());
    drop(scan);

    let scan = load(
        &common::write_file(dir.path(), "ir.tif", &ir_bytes),
        &mem,
        &Linearizer::identity(),
    )
    .unwrap();
    let ir = scan.ir.as_ref().expect("the infrared page is recognised");
    assert_eq!((ir.width, ir.height, ir.channels), (160, 128, 1));
    assert_eq!(
        (scan.level0.width, scan.level0.height, scan.level0.channels),
        (160, 128, 3)
    );
    // Same picture either way.
    assert_eq!(
        classify(&scan.meta, Channels::Rgb, None).scan_type,
        ScanType::RawNegative
    );
}
