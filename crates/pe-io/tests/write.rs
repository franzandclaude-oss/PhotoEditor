//! Writing JPEGs, and the details written into them. Each file is read
//! back with a different library from the one that wrote it.
//!
//! TIFFs are read back with this crate's own reader (Tasks 3 and 4).

#![allow(clippy::unwrap_used)]

use pe_io::{
    Channels, ExportMeta, IoError, JpegWriteOpts, SampleDepth, Samples, TiffSource, TiffWriteOpts,
    TiffWriter, build_xmp, write_jpeg,
};
use std::io::BufReader;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

const W: u32 = 70;
const H: u32 = 130;

/// A smooth pattern, so that JPEG keeps it closely.
fn pattern() -> Vec<u8> {
    let mut rgb = Vec::with_capacity((W * H * 3) as usize);
    for y in 0..H {
        for x in 0..W {
            rgb.extend_from_slice(&[(x * 3) as u8, (y * 255 / H) as u8, ((x + y) / 2) as u8]);
        }
    }
    rgb
}

/// Bytes standing in for a profile: long enough to need two segments.
fn fake_icc() -> Vec<u8> {
    let mut x = 0x1234_5678u32;
    (0..70_000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn opts(meta: Option<ExportMeta>) -> JpegWriteOpts {
    JpegWriteOpts {
        width: W,
        height: H,
        quality: 92,
        icc: fake_icc(),
        ppi: Some(360.0),
        meta,
    }
}

fn details() -> ExportMeta {
    ExportMeta {
        film_stock: Some("Kodak Gold 200".into()),
        camera: Some("Minolta X700".into()),
        location: Some("Whitby".into()),
        copyright: Some("A & B <c>".into()),
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn jpeg_has_icc_and_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.jpg");
    let file = std::fs::File::create(&path).unwrap();
    write_jpeg(file, opts(None), &pattern()).unwrap();

    let bytes = std::fs::read(&path).unwrap();
    let mut decoder = JpegDecoder::new(ZCursor::new(&bytes));
    let pixels = decoder.decode().unwrap();
    let info = decoder.info().unwrap();
    assert_eq!((info.width, info.height), (70, 130));
    assert_eq!(info.components, 3);
    // The size on paper, read from the JFIF header itself: 360 per inch.
    assert_eq!(&bytes[2..4], &[0xFF, 0xE0]);
    assert_eq!(&bytes[6..11], b"JFIF\0");
    assert_eq!(&bytes[13..18], &[1, 0x01, 0x68, 0x01, 0x68]);
    assert_eq!(decoder.icc_profile().unwrap(), fake_icc());

    // The picture is the one that went in, near enough.
    let source = pattern();
    assert_eq!(pixels.len(), source.len());
    let worst = pixels
        .iter()
        .zip(&source)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(worst <= 24, "worst difference {worst}");

    // No details were given, so none are written.
    assert!(decoder.exif().is_none());
    assert!(decoder.xmp().is_none());
    assert!(!contains(&bytes, b"Exif\0\0"));
    assert!(!contains(&bytes, b"ns.adobe.com/xap"));
}

#[test]
fn jpeg_to_memory() {
    let mut bytes = Vec::new();
    write_jpeg(&mut bytes, opts(Some(ExportMeta::default())), &pattern()).unwrap();
    assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
    assert_eq!(&bytes[bytes.len() - 2..], &[0xFF, 0xD9]);
    let mut decoder = JpegDecoder::new(ZCursor::new(&bytes));
    assert_eq!(decoder.decode().unwrap().len(), pattern().len());
    // Empty details are no details.
    assert!(!contains(&bytes, b"Exif\0\0"));
    assert!(!contains(&bytes, b"ns.adobe.com/xap"));

    // No profile and no size on paper is still a JPEG.
    let plain = JpegWriteOpts {
        icc: Vec::new(),
        ppi: None,
        ..opts(None)
    };
    let mut bytes = Vec::new();
    write_jpeg(&mut bytes, plain, &pattern()).unwrap();
    let mut decoder = JpegDecoder::new(ZCursor::new(&bytes));
    decoder.decode().unwrap();
    assert!(decoder.icc_profile().is_none());
}

/// The strings of a little-endian Exif block's first directory, by tag.
fn exif_strings(tiff: &[u8]) -> Vec<(u16, String)> {
    let u16_at = |at: usize| u16::from_le_bytes([tiff[at], tiff[at + 1]]);
    let u32_at = |at: usize| {
        u32::from_le_bytes([tiff[at], tiff[at + 1], tiff[at + 2], tiff[at + 3]]) as usize
    };
    assert_eq!(&tiff[..4], b"II*\0");
    let ifd = u32_at(4);
    let count = usize::from(u16_at(ifd));
    let mut found = Vec::new();
    for i in 0..count {
        let entry = ifd + 2 + i * 12;
        let (tag, kind, len) = (u16_at(entry), u16_at(entry + 2), u32_at(entry + 4));
        assert_eq!(kind, 2, "ASCII");
        let at = if len <= 4 {
            entry + 8
        } else {
            u32_at(entry + 8)
        };
        let text = &tiff[at..at + len];
        assert_eq!(text.last(), Some(&0), "ends with NUL");
        found.push((tag, String::from_utf8(text[..len - 1].to_vec()).unwrap()));
    }
    assert_eq!(u32_at(ifd + 2 + count * 12), 0, "no further directory");
    found
}

#[test]
fn jpeg_exif_has_model_and_copyright() {
    let mut bytes = Vec::new();
    write_jpeg(&mut bytes, opts(Some(details())), &pattern()).unwrap();
    let mut decoder = JpegDecoder::new(ZCursor::new(&bytes));
    decoder.decode().unwrap();

    let exif = decoder.exif().unwrap().clone();
    // Some readers hand the block over with its six-byte label, some without.
    let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(&exif);
    assert_eq!(
        exif_strings(tiff),
        vec![
            (0x0110, "Minolta X700".to_string()),
            (0x8298, "A & B <c>".to_string()),
        ]
    );

    let xmp = String::from_utf8(decoder.xmp().unwrap().clone()).unwrap();
    assert!(xmp.contains("Kodak Gold 200"));
    assert!(xmp.contains("Whitby"));

    // Only what is set is written: a short camera name, and nothing else.
    let only_camera = ExportMeta {
        camera: Some("OM1".into()),
        ..ExportMeta::default()
    };
    let mut bytes = Vec::new();
    write_jpeg(&mut bytes, opts(Some(only_camera)), &pattern()).unwrap();
    let mut decoder = JpegDecoder::new(ZCursor::new(&bytes));
    decoder.decode().unwrap();
    let exif = decoder.exif().unwrap().clone();
    let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(&exif);
    assert_eq!(exif_strings(tiff), vec![(0x0110, "OM1".to_string())]);
}

#[test]
fn xmp_escapes_markup() {
    let packet = build_xmp(&details());
    assert!(packet.contains("A &amp; B &lt;c&gt;"));
    assert!(!packet.contains("A & B"));
    assert!(packet.contains("<dc:subject>"));
    assert!(packet.contains("Kodak Gold 200"));
    assert!(packet.contains("Film: Kodak Gold 200"));
    assert!(packet.contains("<tiff:Model>Minolta X700</tiff:Model>"));
    assert!(packet.contains("<Iptc4xmpCore:Location>Whitby</Iptc4xmpCore:Location>"));
    assert!(packet.starts_with("<?xpacket begin="));
    assert!(packet.trim_end().ends_with("<?xpacket end=\"w\"?>"));

    // Only fields that are set appear.
    let only_place = ExportMeta {
        location: Some("Agonda \"Nico's\"".into()),
        ..ExportMeta::default()
    };
    let packet = build_xmp(&only_place);
    assert!(packet.contains("Agonda &quot;Nico&apos;s&quot;"));
    assert!(!packet.contains("dc:rights"));
    assert!(!packet.contains("dc:subject"));
    assert!(!packet.contains("dc:description"));
    assert!(!packet.contains("tiff:Model"));
}

#[test]
fn jpeg_refuses_what_it_cannot_hold() {
    // The wrong amount of pixels.
    let mut bytes = Vec::new();
    let short = &pattern()[3..];
    assert!(matches!(
        write_jpeg(&mut bytes, opts(None), short),
        Err(IoError::Write(_))
    ));
    assert!(bytes.is_empty());

    // Nothing to write.
    let empty = JpegWriteOpts {
        width: 0,
        ..opts(None)
    };
    assert!(write_jpeg(&mut bytes, empty, &[]).is_err());

    // A JPEG cannot be more than 65,535 pixels on a side.
    let wide = JpegWriteOpts {
        width: 70_000,
        height: 1,
        ..opts(None)
    };
    assert!(matches!(
        write_jpeg(&mut bytes, wide, &vec![0u8; 210_000]),
        Err(IoError::TooLarge(_))
    ));
    assert!(bytes.is_empty());
}

/// Whatever is typed into the details, the export still succeeds and the
/// file is still well formed.
#[test]
fn awkward_details_do_not_break_the_file() {
    let awkward = ExportMeta {
        film_stock: Some("&".repeat(14_000)),
        camera: Some("\0".into()),
        location: Some("é".repeat(66_000)),
        copyright: Some("\u{1}© 2026\u{ffff}\nSté R\0".into()),
    };
    let mut bytes = Vec::new();
    write_jpeg(&mut bytes, opts(Some(awkward.clone())), &pattern()).unwrap();
    let mut decoder = JpegDecoder::new(ZCursor::new(&bytes));
    decoder.decode().unwrap();

    // A camera of nothing but a control character is not a camera.
    let exif = decoder.exif().unwrap().clone();
    let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(&exif);
    assert_eq!(
        exif_strings(tiff),
        vec![(0x8298, "© 2026  Sté R".to_string())]
    );

    let xmp = build_xmp(&awkward);
    assert!(xmp.len() < 60_000, "{}", xmp.len());
    assert!(xmp.contains("© 2026  Sté R"));
    assert!(!xmp.contains("tiff:Model"));
    assert!(
        !xmp.chars()
            .any(|c| c == '\u{ffff}' || (c.is_control() && c != '\n'))
    );

    let nothing = ExportMeta {
        copyright: Some("\u{1}\0".into()),
        ..ExportMeta::default()
    };
    assert!(nothing.is_empty());
}

// ------------------------------------------------------------------ TIFF

fn tiff_opts(channels: Channels, depth: SampleDepth, lzw: bool) -> TiffWriteOpts {
    TiffWriteOpts {
        width: W,
        height: H,
        channels,
        depth,
        lzw,
        icc: Some(fake_icc()),
        ppi: Some(360.0),
        meta: None,
    }
}

/// A pattern that uses every bit of the samples.
fn samples16(channels: usize) -> Vec<u16> {
    (0..W * H)
        .flat_map(|i| (0..channels).map(move |c| (i * 7919 + c as u32 * 104_729) as u16))
        .collect()
}

/// Writes `rows` in bands of `band` rows, and reads the file back.
fn write_and_read(
    opts: TiffWriteOpts,
    all: Samples,
    band: u32,
) -> TiffSource<BufReader<std::fs::File>> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.tif");
    let per_row = all.len() / H as usize;
    let mut writer = TiffWriter::create(std::fs::File::create(&path).unwrap(), opts).unwrap();
    let mut y = 0usize;
    while y < H as usize {
        let n = (band as usize).min(H as usize - y);
        let rows = match &all {
            Samples::U8(v) => Samples::U8(v[y * per_row..(y + n) * per_row].to_vec()),
            Samples::U16(v) => Samples::U16(v[y * per_row..(y + n) * per_row].to_vec()),
        };
        writer.write_rows(&rows).unwrap();
        y += n;
    }
    writer.finish().unwrap();
    let file = std::fs::File::open(&path).unwrap();
    // Kept alive by the reader's open file handle on every system but
    // Windows, where deleting an open file fails: leak the folder there.
    std::mem::forget(dir);
    TiffSource::open(BufReader::new(file)).unwrap()
}

#[test]
fn tiff16_rgb_roundtrip() {
    for lzw in [false, true] {
        let source = samples16(3);
        let mut tiff = write_and_read(
            tiff_opts(Channels::Rgb, SampleDepth::U16, lzw),
            Samples::U16(source.clone()),
            37,
        );
        let page = tiff.image_page().clone();
        assert_eq!((page.width, page.height), (W, H), "lzw {lzw}");
        assert_eq!(tiff.meta().icc.as_deref(), Some(&fake_icc()[..]));
        assert_eq!(tiff.meta().dpi, Some(360.0));
        assert_eq!(tiff.meta().software.as_deref(), Some("PhotoEditor"));
        assert_eq!(
            tiff.read_rows(page.index, 0, H).unwrap(),
            Samples::U16(source),
            "lzw {lzw}"
        );
    }
}

#[test]
fn tiff8_gray_roundtrip() {
    for lzw in [false, true] {
        let source: Vec<u8> = (0..W * H).map(|i| (i * 31 % 251) as u8).collect();
        let mut tiff = write_and_read(
            tiff_opts(Channels::Gray, SampleDepth::U8, lzw),
            Samples::U8(source.clone()),
            64,
        );
        let page = tiff.image_page().clone();
        assert_eq!(page.channels, Channels::Gray);
        assert_eq!(
            tiff.read_rows(page.index, 0, H).unwrap(),
            Samples::U8(source),
            "lzw {lzw}"
        );
    }
}

#[test]
fn tiff_meta_written_and_omitted() {
    let meta = ExportMeta {
        film_stock: Some("Kodak Gold 200".into()),
        camera: Some("Minolta X-700".into()),
        location: None,
        copyright: Some("© Ste 2026".into()),
    };
    let with = write_and_read(
        TiffWriteOpts {
            meta: Some(meta),
            ..tiff_opts(Channels::Rgb, SampleDepth::U8, true)
        },
        Samples::U8(vec![128; (W * H * 3) as usize]),
        64,
    );
    let xmp = with.meta().xmp.clone().unwrap();
    assert!(xmp.contains("Kodak Gold 200"), "{xmp}");
    assert!(xmp.contains("© Ste 2026"), "{xmp}");

    let without = write_and_read(
        tiff_opts(Channels::Rgb, SampleDepth::U8, true),
        Samples::U8(vec![128; (W * H * 3) as usize]),
        64,
    );
    assert!(without.meta().xmp.is_none());
}

#[test]
fn tiff_writer_refuses_wrong_rows() {
    let dir = tempfile::tempdir().unwrap();
    let file = std::fs::File::create(dir.path().join("x.tif")).unwrap();
    let mut writer =
        TiffWriter::create(file, tiff_opts(Channels::Rgb, SampleDepth::U16, false)).unwrap();
    // 8-bit samples for a 16-bit file, and a part row.
    assert!(
        writer
            .write_rows(&Samples::U8(vec![0; (W * 3) as usize]))
            .is_err()
    );
    assert!(writer.write_rows(&Samples::U16(vec![0; 5])).is_err());
    // Finishing before every row is written is an error, not a short file.
    assert!(writer.finish().is_err());
    // A side of zero is refused when the writer is made.
    let file = std::fs::File::create(dir.path().join("y.tif")).unwrap();
    let zero = TiffWriteOpts {
        width: 0,
        ..tiff_opts(Channels::Rgb, SampleDepth::U8, false)
    };
    assert!(matches!(
        TiffWriter::create(file, zero),
        Err(IoError::Write(_))
    ));
}

/// The file's bytes, written in bands of `band` rows.
fn tiff_bytes(opts: TiffWriteOpts, all: &[u16], band: usize) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.tif");
    let per_row = all.len() / H as usize;
    let mut writer = TiffWriter::create(std::fs::File::create(&path).unwrap(), opts).unwrap();
    for rows in all.chunks(band * per_row) {
        writer.write_rows(&Samples::U16(rows.to_vec())).unwrap();
    }
    writer.finish().unwrap();
    std::fs::read(&path).unwrap()
}

#[test]
fn tiff_is_the_same_however_the_rows_arrive() {
    // One row at a time, a strip's worth at a time, odd bands, and all at
    // once (every strip in one call) must give the same file.
    for lzw in [false, true] {
        let source = samples16(3);
        let opts = || tiff_opts(Channels::Rgb, SampleDepth::U16, lzw);
        let one = tiff_bytes(opts(), &source, 1);
        for band in [64, 37, 200, H as usize] {
            assert!(
                tiff_bytes(opts(), &source, band) == one,
                "lzw {lzw}, bands of {band}"
            );
        }
    }
}
