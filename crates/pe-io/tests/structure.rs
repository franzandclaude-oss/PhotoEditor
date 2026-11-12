//! Structure, page roles and metadata of TIFF files, without reading pixels.

#![allow(clippy::unwrap_used)]

mod common;

use common::{at, long, short};
use pe_io::{
    Channels, Compression, IoError, PageInfo, PageRole, SampleDepth, TiffSource, limits,
    parse_silverfast_xmp,
};
use pe_testkit::{Chan, Comp, Depth, Endian, PageSpec, Strips, hdri_raw, write_tiff};
use std::io::Cursor;

fn open(bytes: &[u8]) -> Result<TiffSource<Cursor<&[u8]>>, IoError> {
    TiffSource::open(Cursor::new(bytes))
}

fn roles(src: &TiffSource<Cursor<&[u8]>>) -> Vec<PageRole> {
    src.pages().iter().map(|p| p.role).collect()
}

#[test]
fn hdri_three_pages_get_roles() {
    let file = hdri_raw(64, 48);
    let src = open(&file).unwrap();
    assert_eq!(
        roles(&src),
        [PageRole::Image, PageRole::Thumbnail, PageRole::Infrared]
    );
    assert_eq!(
        src.image_page(),
        &PageInfo {
            index: 0,
            width: 64,
            height: 48,
            depth: SampleDepth::U16,
            channels: Channels::Rgb,
            compression: Compression::None,
            role: PageRole::Image,
        }
    );
    assert_eq!(
        src.ir_page(),
        Some(&PageInfo {
            index: 2,
            width: 64,
            height: 48,
            depth: SampleDepth::U16,
            channels: Channels::Gray,
            compression: Compression::None,
            role: PageRole::Infrared,
        })
    );
    let thumbnail = &src.pages()[1];
    assert_eq!((thumbnail.width, thumbnail.height), (21, 16));
    // Metadata comes from the image page, not the infrared one (3200 dpi).
    assert_eq!(src.meta().dpi, Some(300.0));
    assert_eq!(src.meta().software.as_deref(), Some("SilverFast 9.2.9"));
    let silverfast = src.meta().silverfast.as_ref().unwrap();
    assert_eq!(silverfast.hdr_scan, Some(true));
    assert_eq!(src.meta().icc, None);
}

#[test]
fn two_page_silverfast_picks_full_res() {
    let file = write_tiff(
        &[
            PageSpec::new(100, 80, Depth::U8, Chan::Rgb),
            PageSpec::new(25, 20, Depth::U8, Chan::Rgb),
        ],
        Endian::Little,
    );
    let src = open(&file).unwrap();
    assert_eq!(src.image_page().index, 0);
    assert_eq!(roles(&src), [PageRole::Image, PageRole::Thumbnail]);
    assert_eq!(src.ir_page(), None);

    // The full-resolution page wins wherever it is in the file.
    let file = write_tiff(
        &[
            PageSpec::new(25, 20, Depth::U8, Chan::Rgb),
            PageSpec::new(100, 80, Depth::U8, Chan::Rgb),
        ],
        Endian::Little,
    );
    let src = open(&file).unwrap();
    assert_eq!(src.image_page().index, 1);
    assert_eq!(roles(&src), [PageRole::Thumbnail, PageRole::Image]);
}

#[test]
fn same_size_gray_next_to_gray_is_not_ir() {
    let page = PageSpec::new(32, 32, Depth::U16, Chan::Gray);
    let file = write_tiff(&[page.clone(), page], Endian::Little);
    let src = open(&file).unwrap();
    assert_eq!(src.ir_page(), None);
    assert_eq!(roles(&src), [PageRole::Image, PageRole::Thumbnail]);
    assert_eq!(src.image_page().index, 0, "the first page wins a tie");
}

#[test]
fn infrared_needs_sixteen_bit_gray_of_the_same_size() {
    let rgb = PageSpec::new(32, 24, Depth::U16, Chan::Rgb);
    for other in [
        PageSpec::new(32, 24, Depth::U8, Chan::Gray),
        PageSpec::new(32, 23, Depth::U16, Chan::Gray),
        PageSpec::new(32, 24, Depth::U16, Chan::Rgb),
    ] {
        let file = write_tiff(&[rgb.clone(), other.clone()], Endian::Little);
        let src = open(&file).unwrap();
        assert_eq!(src.ir_page(), None, "{other:?}");
        assert_eq!(roles(&src), [PageRole::Image, PageRole::Thumbnail]);
    }
}

#[test]
fn metadata_is_read() {
    let icc: Vec<u8> = (0..=255u8).cycle().take(3001).collect();
    let page = PageSpec {
        icc: Some(icc.clone()),
        dpi: Some(300.0),
        software: Some("SilverFast 9.2.6".to_string()),
        xmp: Some("<x:xmpmeta>plain</x:xmpmeta>".to_string()),
        ..PageSpec::new(12, 9, Depth::U16, Chan::Rgb)
    };
    for endian in [Endian::Little, Endian::Big] {
        let file = write_tiff(std::slice::from_ref(&page), endian);
        let src = open(&file).unwrap();
        let meta = src.meta();
        assert_eq!(meta.icc.as_deref(), Some(&icc[..]));
        assert_eq!(meta.dpi, Some(300.0));
        assert_eq!(meta.software.as_deref(), Some("SilverFast 9.2.6"));
        assert_eq!(meta.xmp.as_deref(), Some("<x:xmpmeta>plain</x:xmpmeta>"));
        assert_eq!(meta.silverfast, None);
    }

    // A page with none of it.
    let file = write_tiff(
        &[PageSpec::new(12, 9, Depth::U16, Chan::Rgb)],
        Endian::Little,
    );
    let src = open(&file).unwrap();
    let meta = src.meta();
    assert_eq!(
        (
            &meta.icc,
            &meta.xmp,
            &meta.silverfast,
            meta.dpi,
            &meta.software
        ),
        (&None, &None, &None, None, &None)
    );
}

#[test]
fn silverfast_xmp_parsed() {
    let xmp = include_str!("data/silverfast_hdri.xmp");
    let info = parse_silverfast_xmp(xmp).unwrap();
    assert_eq!(info.negative, Some(true));
    assert_eq!(info.gamma, Some(1.0));
    assert_eq!(info.hdr_scan, Some(true));
    assert_eq!(info.film_type.as_deref(), Some("<Standard>"));

    // The same packet, read out of a file.
    let file = hdri_raw(16, 12);
    let src = open(&file).unwrap();
    assert_eq!(src.meta().xmp.as_deref(), Some(xmp));
    assert_eq!(src.meta().silverfast.as_ref(), Some(&info));
}

#[test]
fn silverfast_values_other_than_the_sample() {
    let packet =
        |attributes: &str| format!("<rdf:Description xmlns:Silverfast=\"LSI/\" {attributes}/>");
    let info = parse_silverfast_xmp(&packet(
        "Silverfast:GammaMakernotes=\"1\" Silverfast:HDRScan=\"No\" \
         Silverfast:Negative=\"No\" Silverfast:FilmType=\"Portra &amp; &quot;400&quot;\" \
         Silverfast:Gamma=\"2.2\"",
    ))
    .unwrap();
    assert_eq!(info.negative, Some(false));
    assert_eq!(info.hdr_scan, Some(false));
    assert_eq!(info.gamma, Some(2.2));
    assert_eq!(info.film_type.as_deref(), Some("Portra & \"400\""));

    // Only the look-alike attribute and the escaped blob: no gamma.
    let info = parse_silverfast_xmp(&packet(
        "Silverfast:GammaMakernotes=\"1\" Silverfast:Negative=\"Yes\" \
         Silverfast:ScanFrames=\"&lt;GammaIn&gt;1.0&lt;/GammaIn&gt;&lt;FilmType&gt;x&lt;/FilmType&gt;\"",
    ))
    .unwrap();
    assert_eq!(info.negative, Some(true));
    assert_eq!(info.gamma, None);
    assert_eq!(info.film_type, None);
    assert_eq!(info.hdr_scan, None);

    // Values that make no sense are dropped, not guessed.
    let info = parse_silverfast_xmp(&packet(
        "Silverfast:Negative=\"Maybe\" Silverfast:Gamma=\"fast\" Silverfast:HDRScan=\"Yes\"",
    ))
    .unwrap();
    assert_eq!(info.negative, None);
    assert_eq!(info.gamma, None);
    assert_eq!(info.hdr_scan, Some(true));
}

#[test]
fn xmp_without_silverfast_is_none() {
    let adobe = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 9.1-c002">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/"
   xmp:CreatorTool="Adobe Photoshop 26.0 (Macintosh)"
   photoshop:ColorMode="3"
   photoshop:Gamma="2.2"
   photoshop:Negative="Yes"/>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
    assert_eq!(parse_silverfast_xmp(adobe), None);
    assert_eq!(parse_silverfast_xmp(""), None);
}

#[test]
fn cmyk_is_unsupported_with_reason() {
    let tail = common::tail_at(9);
    let entries = [
        long(256, 4),
        long(257, 4),
        at(258, common::SHORT, 4, tail),
        short(259, 1),
        short(262, 5), // separated: CMYK
        long(273, tail + 8),
        short(277, 4),
        long(278, 4),
        long(279, 64),
    ];
    let mut data: Vec<u8> = [8u16; 4].iter().flat_map(|v| v.to_le_bytes()).collect();
    data.extend([0x80; 64]);
    let file = common::one_page(&entries, &data);
    match open(&file) {
        Err(IoError::Unsupported { found }) => assert!(found.contains("CMYK"), "{found}"),
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn other_unsupported_layouts_name_what_was_found() {
    // Each case changes or adds entries of a valid 4×4 8-bit grey page.
    let cases: [(&str, Vec<common::Entry>); 8] = [
        ("1-bit", vec![short(258, 1)]),
        ("32-bit", vec![short(258, 32)]),
        ("JPEG", vec![short(259, 7)]),
        ("PackBits", vec![short(259, 32773)]),
        ("palette", vec![short(262, 3)]),
        ("tile", vec![long(322, 4), long(323, 4)]),
        ("float", vec![short(258, 16), short(339, 3)]),
        ("WhiteIsZero", vec![short(262, 0)]),
    ];
    for (word, changes) in cases {
        let count = 9 + changes
            .iter()
            .filter(|c| !matches!(c.tag, 258 | 259 | 262))
            .count();
        let mut entries = common::small_gray_page(common::tail_at(count));
        for change in changes {
            match entries.iter_mut().find(|e| e.tag == change.tag) {
                Some(entry) => *entry = change,
                None => entries.push(change),
            }
        }
        entries.sort_by_key(|e| e.tag);
        let file = common::one_page(&entries, &[0; 32]);
        match open(&file) {
            Err(IoError::Unsupported { found }) => {
                assert!(
                    found.to_lowercase().contains(&word.to_lowercase()),
                    "{word}: {found}"
                );
            }
            other => panic!("{word}: expected Unsupported, got {other:?}"),
        }
    }

    // Planar RGB and RGB with an alpha channel.
    let rgb = |extra: Vec<common::Entry>, samples: u16| {
        let count = 9 + extra.len();
        let tail = common::tail_at(count);
        let mut entries = vec![
            long(256, 2),
            long(257, 2),
            at(258, common::SHORT, u32::from(samples), tail),
            short(259, 1),
            short(262, 2),
            long(273, tail + 8),
            short(277, samples),
            long(278, 2),
            long(279, 16),
        ];
        entries.extend(extra);
        entries.sort_by_key(|e| e.tag);
        let mut data: Vec<u8> = [8u16; 4].iter().flat_map(|v| v.to_le_bytes()).collect();
        data.extend([0; 16]);
        common::one_page(&entries, &data)
    };
    for (word, file) in [
        ("plane", rgb(vec![short(284, 2)], 3)),
        ("alpha", rgb(vec![short(338, 2)], 4)),
    ] {
        match open(&file) {
            Err(IoError::Unsupported { found }) => assert!(found.contains(word), "{found}"),
            other => panic!("{word}: expected Unsupported, got {other:?}"),
        }
    }
}

#[test]
fn malformed_format_tags_are_unsupported_not_defaulted() {
    // Each case replaces or adds one entry of a valid 4×4 8-bit grey page
    // with one that is there but is not a single number. Falling back to
    // the tag's default would read the pixels the wrong way.
    let two = |tag: u16| at(tag, common::SHORT, 2, 0x0001_0001);
    let text = |tag: u16| at(tag, 2, 1, 1);
    let cases = [
        ("Compression", two(259)),
        ("Compression as text", text(259)),
        ("FillOrder", two(266)),
        ("SamplesPerPixel", two(277)),
        ("RowsPerStrip", two(278)),
        ("PlanarConfiguration", two(284)),
        ("Predictor", two(317)),
        ("Predictor as text", text(317)),
    ];
    for (name, change) in cases {
        let added = usize::from(!matches!(change.tag, 259 | 277 | 278));
        let mut entries = common::small_gray_page(common::tail_at(9 + added));
        match entries.iter_mut().find(|e| e.tag == change.tag) {
            Some(entry) => *entry = change,
            None => entries.push(change),
        }
        entries.sort_by_key(|e| e.tag);
        let file = common::one_page(&entries, &[0; 16]);
        match open(&file) {
            Err(IoError::Unsupported { found }) => {
                assert!(found.contains("cannot be understood"), "{name}: {found}");
            }
            other => panic!("{name}: expected Unsupported, got {other:?}"),
        }
    }
}

#[test]
fn reversed_bit_order_is_unsupported() {
    let page = |fill_order: u16| {
        let mut entries = common::small_gray_page(common::tail_at(10));
        entries.push(short(266, fill_order));
        entries.sort_by_key(|e| e.tag);
        common::one_page(&entries, &[0; 16])
    };
    assert!(open(&page(1)).is_ok());
    for value in [2, 0, 7] {
        match open(&page(value)) {
            Err(IoError::Unsupported { found }) => {
                assert!(found.contains("bit order"), "{found}");
            }
            other => panic!("FillOrder {value}: expected Unsupported, got {other:?}"),
        }
    }
}

#[test]
fn lzw_strip_over_the_limit_is_too_large() {
    let file = common::hostile_lzw_strip_over_limit();
    assert!(matches!(open(&file), Err(IoError::TooLarge(_))));
    // The same strip without compression is not held whole, so it is not
    // this limit that refuses it.
    let file = common::hostile_strip_past_end();
    assert!(matches!(open(&file), Err(IoError::Truncated)));
}

#[test]
fn big_endian_parses() {
    let pages = [
        PageSpec {
            strips: Strips::Rows(5),
            comp: Comp::LzwPredictor2,
            icc: Some(vec![9; 77]),
            dpi: Some(2400.0),
            software: Some("Test".to_string()),
            ..PageSpec::new(40, 30, Depth::U16, Chan::Rgb)
        },
        PageSpec {
            comp: Comp::Lzw,
            ..PageSpec::new(10, 7, Depth::U8, Chan::Rgb)
        },
        PageSpec {
            strips: Strips::PerRow,
            ..PageSpec::new(40, 30, Depth::U16, Chan::Gray)
        },
    ];
    let little = write_tiff(&pages, Endian::Little);
    let big = write_tiff(&pages, Endian::Big);
    assert_ne!(little, big);
    let little = open(&little).unwrap();
    let big = open(&big).unwrap();
    assert_eq!(big.pages(), little.pages());
    assert_eq!(big.meta(), little.meta());
    assert_eq!(
        big.pages(),
        [
            PageInfo {
                index: 0,
                width: 40,
                height: 30,
                depth: SampleDepth::U16,
                channels: Channels::Rgb,
                compression: Compression::Lzw { predictor2: true },
                role: PageRole::Image,
            },
            PageInfo {
                index: 1,
                width: 10,
                height: 7,
                depth: SampleDepth::U8,
                channels: Channels::Rgb,
                compression: Compression::Lzw { predictor2: false },
                role: PageRole::Thumbnail,
            },
            PageInfo {
                index: 2,
                width: 40,
                height: 30,
                depth: SampleDepth::U16,
                channels: Channels::Gray,
                compression: Compression::None,
                role: PageRole::Infrared,
            },
        ]
    );
    assert_eq!(big.meta().dpi, Some(2400.0));
}

#[test]
fn undecodable_extra_page_is_skipped() {
    let mut file = write_tiff(
        &[PageSpec::new(40, 30, Depth::U8, Chan::Rgb)],
        Endian::Little,
    );
    common::append_page(
        &mut file,
        |tail| {
            vec![
                long(256, 20),
                long(257, 15),
                short(258, 8),
                short(259, 7), // JPEG
                short(262, 1),
                long(273, tail),
                short(277, 1),
                long(278, 15),
                long(279, 24),
            ]
        },
        &[0xff; 24],
    );
    let src = open(&file).unwrap();
    assert_eq!(roles(&src), [PageRole::Image, PageRole::Thumbnail]);
    assert_eq!(src.image_page().index, 0);
    let second = &src.pages()[1];
    assert_eq!((second.index, second.width, second.height), (1, 20, 15));
}

#[test]
fn damaged_thumbnail_does_not_fail_the_file() {
    // A second page whose strip lies beyond the end of the file.
    let mut file = write_tiff(
        &[PageSpec::new(40, 30, Depth::U8, Chan::Rgb)],
        Endian::Little,
    );
    common::append_page(
        &mut file,
        |_| {
            let mut page = common::small_gray_page(0x7fff_0000);
            page.push(at(700, common::BYTE, 65 << 20, 0x7fff_0000));
            page
        },
        &[],
    );
    let src = open(&file).unwrap();
    assert_eq!(roles(&src), [PageRole::Image, PageRole::Thumbnail]);
}

#[test]
fn large_xmp_is_read() {
    let xmp = "<x>".to_string() + &"y".repeat((2 << 20) - 3);
    assert_eq!(xmp.len(), 2 << 20);
    let page = PageSpec {
        xmp: Some(xmp.clone()),
        ..PageSpec::new(8, 8, Depth::U8, Chan::Rgb)
    };
    let file = write_tiff(&[page], Endian::Little);
    let src = open(&file).unwrap();
    let got = src.meta().xmp.as_ref().unwrap();
    assert_eq!(got.len(), 2 << 20);
    assert_eq!(got, &xmp);
}

#[test]
fn huge_claim_in_a_tiny_file_is_refused() {
    let huge = common::hostile_huge_dimensions();
    let past_end = common::hostile_strip_past_end();
    let tiny_lzw = common::hostile_lzw_tiny_payload();
    for file in [&huge, &past_end, &tiny_lzw] {
        assert!(file.len() < 1024, "{} bytes", file.len());
    }

    match open(&huge) {
        Err(IoError::TooLarge(what)) => {
            assert!(what.contains("90000"), "{what}");
        }
        other => panic!("expected TooLarge, got {other:?}"),
    }
    assert!(matches!(open(&past_end), Err(IoError::Truncated)));
    assert!(matches!(open(&tiny_lzw), Err(IoError::Truncated)));
}

#[test]
fn limits_are_inclusive() {
    // One strip per page is declared but never read here, so a page can
    // claim any size as long as its (LZW) strip could decode to it.
    let page = |width: u32, height: u32| {
        let pixels = u64::from(width) * u64::from(height);
        let payload = pixels.div_ceil(limits::MAX_LZW_EXPANSION) as usize;
        let tail = common::tail_at(9);
        let entries = [
            long(256, width),
            long(257, height),
            short(258, 8),
            short(259, 5),
            short(262, 1),
            long(273, tail),
            short(277, 1),
            long(278, height),
            long(279, payload as u32),
        ];
        common::one_page(&entries, &vec![0; payload])
    };
    assert!(open(&page(limits::MAX_SIDE, 5_000)).is_ok());
    assert!(matches!(
        open(&page(limits::MAX_SIDE + 1, 4_000)),
        Err(IoError::TooLarge(_))
    ));
    assert!(open(&page(25_000, 20_000)).is_ok());
    assert!(matches!(
        open(&page(25_000, 20_001)),
        Err(IoError::TooLarge(_))
    ));
}

#[test]
fn strip_tables_must_match_the_page() {
    // 4×4 grey in strips of one row needs four strips; this file lists one.
    let tail = common::tail_at(9);
    let mut entries = common::small_gray_page(tail);
    entries[7] = long(278, 1);
    let file = common::one_page(&entries, &[0; 16]);
    assert!(matches!(open(&file), Err(IoError::Truncated)));

    // An uncompressed strip one byte short of its rows.
    let mut entries = common::small_gray_page(tail);
    entries[8] = long(279, 15);
    let file = common::one_page(&entries, &[0; 16]);
    assert!(matches!(open(&file), Err(IoError::Truncated)));

    // A strip that ends one byte past the end of the file.
    let entries = common::small_gray_page(tail);
    let file = common::one_page(&entries, &[0; 15]);
    assert!(matches!(open(&file), Err(IoError::Truncated)));
    let file = common::one_page(&entries, &[0; 16]);
    assert!(open(&file).is_ok());
}

#[test]
fn page_chain_is_bounded() {
    // An IFD whose next-page pointer is its own offset.
    let entries = common::small_gray_page(common::tail_at(9));
    let mut file = common::header(8);
    file.extend(common::ifd(&entries, 8));
    file.extend([0; 16]);
    assert!(matches!(open(&file), Err(IoError::Read(_))));

    // Two IFDs pointing at each other.
    let second = common::tail_at(9) + 16;
    let mut file = common::header(8);
    file.extend(common::ifd(&entries, second));
    file.extend([0; 16]);
    file.extend(common::ifd(&entries, 8));
    assert!(matches!(open(&file), Err(IoError::Read(_))));

    let pages = |n: usize| -> Vec<PageSpec> {
        (0..n)
            .map(|i| PageSpec::new(8 + i as u32, 8, Depth::U8, Chan::Gray))
            .collect()
    };
    let seventeen = write_tiff(&pages(17), Endian::Little);
    match open(&seventeen) {
        Err(IoError::Unsupported { found }) => {
            assert!(found.contains("17"), "{found}");
            assert!(found.contains("pages"), "{found}");
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
    assert_eq!(limits::MAX_PAGES, 16);
    let sixteen = write_tiff(&pages(16), Endian::Little);
    let src = open(&sixteen).unwrap();
    assert_eq!(src.pages().len(), 16);
    assert_eq!(src.image_page().index, 15);
}

#[test]
fn oversized_tag_is_refused() {
    let file = common::oversized_xmp_tag();
    assert!(matches!(open(&file), Err(IoError::TooLarge(_))));

    // The same page without the tag is fine: the tag is what was refused.
    let entries = common::small_gray_page(common::tail_at(9));
    let file = common::one_page(&entries, &[0; 16]);
    assert!(open(&file).is_ok());
}

#[test]
fn scanner_quirks_are_tolerated() {
    // What real SilverFast files do: width and height as SHORT, the IFD
    // after the pixel data it describes, and a meaningless resolution.
    let pixels = 8u32;
    let ifd_at = pixels + 12;
    let rational_at = ifd_at + 2 + 12 * 11 + 4;
    let entries = [
        long(254, 0),
        short(256, 3),
        short(257, 4),
        short(258, 8),
        short(259, 1),
        short(262, 1),
        long(273, pixels),
        short(277, 1),
        short(278, 4),
        long(279, 12),
        at(282, common::RATIONAL, 1, rational_at),
    ];
    let mut file = common::header(ifd_at);
    file.extend([7; 12]);
    file.extend(common::ifd(&entries, 0));
    file.extend([0; 8]); // 0/0
    let src = open(&file).unwrap();
    assert_eq!(
        src.pages(),
        [PageInfo {
            index: 0,
            width: 3,
            height: 4,
            depth: SampleDepth::U8,
            channels: Channels::Gray,
            compression: Compression::None,
            role: PageRole::Image,
        }]
    );
    assert_eq!(src.meta().dpi, None);
}

#[test]
fn files_that_are_not_tiffs_are_plain_errors() {
    for bytes in [
        &b""[..],
        &b"II"[..],
        &b"\xff\xd8\xff\xe0 a JPEG, not a TIFF"[..],
        &b"II*\0\0\0\0\0"[..],   // no pages
        &b"II*\0\x40\0\0\0"[..], // first page beyond the end
    ] {
        let result = open(bytes);
        assert!(
            matches!(result, Err(IoError::Read(_) | IoError::Truncated)),
            "{bytes:?}: {:?}",
            result.map(|_| ())
        );
    }
    let bigtiff = b"II+\0\x08\0\0\0\x10\0\0\0\0\0\0\0";
    match open(bigtiff) {
        Err(IoError::Unsupported { found }) => assert!(found.contains("BigTIFF"), "{found}"),
        other => panic!("expected Unsupported, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn error_messages_are_plain_sentences() {
    let text = IoError::Unsupported {
        found: "CMYK colour".to_string(),
    }
    .to_string();
    assert_eq!(text, "This kind of TIFF isn't supported: CMYK colour.");
    assert_eq!(
        IoError::Truncated.to_string(),
        "The file appears to be damaged or incomplete."
    );
    assert_eq!(
        IoError::Busy.to_string(),
        "Busy reading another large file."
    );
}
