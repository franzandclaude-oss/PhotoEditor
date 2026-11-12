//! Hand-built TIFF headers for the cases the fixture generator cannot (and
//! should not) produce: files that lie about their size, loop, or use
//! formats the reader refuses. Everything here is little-endian.

#![allow(dead_code)]

pub const BYTE: u16 = 1;
pub const SHORT: u16 = 3;
pub const LONG: u16 = 4;
pub const RATIONAL: u16 = 5;

/// One 12-byte IFD entry. `value` is the inline value or the offset of the
/// data, whichever the type and count call for.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub tag: u16,
    pub typ: u16,
    pub count: u32,
    pub value: u32,
}

/// A single SHORT, stored inline.
pub fn short(tag: u16, value: u16) -> Entry {
    Entry {
        tag,
        typ: SHORT,
        count: 1,
        value: u32::from(value),
    }
}

/// A single LONG, stored inline.
pub fn long(tag: u16, value: u32) -> Entry {
    Entry {
        tag,
        typ: LONG,
        count: 1,
        value,
    }
}

/// `count` values of `typ` stored at `offset`.
pub fn at(tag: u16, typ: u16, count: u32, offset: u32) -> Entry {
    Entry {
        tag,
        typ,
        count,
        value: offset,
    }
}

/// The 8-byte file header pointing at the first IFD.
pub fn header(first_ifd: u32) -> Vec<u8> {
    let mut out = b"II*\0".to_vec();
    out.extend(first_ifd.to_le_bytes());
    out
}

/// Bytes of one IFD whose next-page pointer is `next`.
pub fn ifd(entries: &[Entry], next: u32) -> Vec<u8> {
    let mut out = (entries.len() as u16).to_le_bytes().to_vec();
    for e in entries {
        out.extend(e.tag.to_le_bytes());
        out.extend(e.typ.to_le_bytes());
        out.extend(e.count.to_le_bytes());
        out.extend(e.value.to_le_bytes());
    }
    out.extend(next.to_le_bytes());
    out
}

/// Where the tail of a [`one_page`] file with this many entries starts.
pub fn tail_at(entries: usize) -> u32 {
    8 + 2 + 12 * entries as u32 + 4
}

/// A file with one IFD at offset 8, followed directly by `tail`.
pub fn one_page(entries: &[Entry], tail: &[u8]) -> Vec<u8> {
    let mut out = header(8);
    out.extend(ifd(entries, 0));
    assert_eq!(out.len() as u32, tail_at(entries.len()));
    out.extend(tail);
    out
}

/// Appends a page to a finished little-endian file and links it to the end
/// of the page chain. `entries` is given the offset at which `tail` will lie.
pub fn append_page(file: &mut Vec<u8>, entries: impl Fn(u32) -> Vec<Entry>, tail: &[u8]) {
    let rd32 = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let mut link = 4;
    loop {
        let off = rd32(file, link) as usize;
        if off == 0 {
            break;
        }
        let n = u16::from_le_bytes([file[off], file[off + 1]]) as usize;
        link = off + 2 + 12 * n;
    }
    if file.len() % 2 == 1 {
        file.push(0);
    }
    let ifd_at = file.len() as u32;
    let count = entries(0).len() as u32;
    let entries = entries(ifd_at + 2 + 12 * count + 4);
    file[link..link + 4].copy_from_slice(&ifd_at.to_le_bytes());
    file.extend(ifd(&entries, 0));
    file.extend(tail);
}

/// A valid 4×4 8-bit grey page whose 16 pixel bytes lie at `pixels`.
pub fn small_gray_page(pixels: u32) -> Vec<Entry> {
    vec![
        long(256, 4),
        long(257, 4),
        short(258, 8),
        short(259, 1),
        short(262, 1),
        long(273, pixels),
        short(277, 1),
        long(278, 4),
        long(279, 16),
    ]
}

/// 90,000 × 90,000 pixels claimed by a file of about 130 bytes.
pub fn hostile_huge_dimensions() -> Vec<u8> {
    let entries = [
        long(256, 90_000),
        long(257, 90_000),
        short(258, 8),
        short(259, 1),
        short(262, 1),
        long(273, tail_at(9)),
        short(277, 1),
        long(278, 90_000),
        long(279, 16),
    ];
    one_page(&entries, &[0; 16])
}

/// A 20,000 × 20,000 16-bit RGB page in one strip.
fn big_rgb16(compression: u16, byte_count: u32, payload: usize) -> Vec<u8> {
    let tail = tail_at(9);
    let entries = [
        long(256, 20_000),
        long(257, 20_000),
        at(258, SHORT, 3, tail),
        short(259, compression),
        short(262, 2),
        long(273, tail + 6),
        short(277, 3),
        long(278, 20_000),
        long(279, byte_count),
    ];
    let mut data = [16u16; 3]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect::<Vec<u8>>();
    data.extend(std::iter::repeat_n(0x55, payload));
    one_page(&entries, &data)
}

/// 20,000 × 20,000 16-bit RGB, uncompressed: the strip claims its full
/// 2.4 GB, of which the file holds 32 bytes.
pub fn hostile_strip_past_end() -> Vec<u8> {
    big_rgb16(1, 2_400_000_000, 32)
}

/// The same page as one LZW strip with a 100-byte payload, which cannot
/// possibly decode to 2.4 GB.
pub fn hostile_lzw_tiny_payload() -> Vec<u8> {
    big_rgb16(5, 100, 100)
}

/// A valid small page carrying an XMP tag that declares 65 MiB.
pub fn oversized_xmp_tag() -> Vec<u8> {
    let tail = tail_at(10);
    let mut entries = small_gray_page(tail);
    entries.push(at(700, BYTE, 65 << 20, tail));
    one_page(&entries, &[0; 16])
}

/// The same page as one LZW strip of 600 kB: enough to decode to its
/// 2.4 GB by the expansion rule, but more than one strip may hold.
pub fn hostile_lzw_strip_over_limit() -> Vec<u8> {
    big_rgb16(5, 600_000, 600_000)
}

/// An 8-bit RGB page in one LZW strip whose compressed bytes are `payload`.
pub fn lzw_rgb8_page(width: u32, height: u32, payload: &[u8]) -> Vec<u8> {
    let tail = tail_at(9);
    let entries = [
        long(256, width),
        long(257, height),
        at(258, SHORT, 3, tail),
        short(259, 5),
        short(262, 2),
        long(273, tail + 6),
        short(277, 3),
        long(278, height),
        long(279, payload.len() as u32),
    ];
    let mut data = [8u16; 3]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect::<Vec<u8>>();
    data.extend(payload);
    one_page(&entries, &data)
}
