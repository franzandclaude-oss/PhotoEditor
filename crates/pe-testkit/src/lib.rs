//! Deterministic TIFF fixtures for tests.
//!
//! The reader in `pe-io` has to be tested against every layout found in real
//! scans without committing photographs, and without the fixtures being
//! written by the same library that reads them. This crate therefore writes
//! TIFF files by hand: the only thing it shares with the reader is the LZW
//! codec (`weezl`), which is why `pe-io` also carries one golden file made by
//! different software.
//!
//! Every pixel of every fixture follows [`pattern`], so a reader can be
//! checked exactly.
//!
//! This is test support code: it panics on impossible requests (a zero-sized
//! page, a file over 4 GiB) instead of returning errors.

mod negative;
pub use negative::*;

/// Bits per sample of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    U8,
    U16,
}

/// Channel layout of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chan {
    Gray,
    Rgb,
}

/// How the rows of a page are divided into strips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strips {
    /// One strip per row (what SilverFast writes).
    PerRow,
    /// The whole page in one strip.
    Single,
    /// This many rows per strip; the last strip may be shorter.
    Rows(u32),
}

/// Compression of a page's strips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comp {
    None,
    Lzw,
    /// LZW after horizontal differencing (TIFF predictor 2).
    LzwPredictor2,
}

/// Byte order of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endian {
    Little,
    Big,
}

/// One page (IFD) of a fixture file.
#[derive(Debug, Clone, PartialEq)]
pub struct PageSpec {
    pub width: u32,
    pub height: u32,
    pub depth: Depth,
    pub chan: Chan,
    pub strips: Strips,
    pub comp: Comp,
    /// Written as tag 34675 (ICC profile).
    pub icc: Option<Vec<u8>>,
    /// Written as tag 700 (XMP packet).
    pub xmp: Option<String>,
    /// Written as tags 282, 283 (resolution) and 296 (unit: inch).
    pub dpi: Option<f32>,
    /// Written as tag 305 (software).
    pub software: Option<String>,
}

impl PageSpec {
    /// A page with one uncompressed strip and no metadata.
    pub fn new(width: u32, height: u32, depth: Depth, chan: Chan) -> Self {
        Self {
            width,
            height,
            depth,
            chan,
            strips: Strips::Single,
            comp: Comp::None,
            icc: None,
            xmp: None,
            dpi: None,
            software: None,
        }
    }
}

/// The XMP packet `hdri_raw` embeds: a trimmed copy of what SilverFast writes
/// into an HDRi RAW scan, with the real element and attribute shape.
pub const SILVERFAST_HDRI_XMP: &str = include_str!("../../pe-io/tests/data/silverfast_hdri.xmp");

/// Deterministic pixel value used by every fixture: lets readers be checked exactly.
///
/// `x`, `y` are the pixel position and `c` the channel index. The result is
/// 0..=250 for `U8` and the same value times 257 for `U16`.
pub fn pattern(x: u32, y: u32, c: u32, depth: Depth) -> u16 {
    let v = ((u64::from(x) * 7 + u64::from(y) * 13 + u64::from(c) * 101) % 251) as u16;
    match depth {
        Depth::U8 => v,
        Depth::U16 => v * 257,
    }
}

/// Writes a TIFF file with one IFD per entry of `pages`, in order.
///
/// Every IFD, with its tag data, is written before that page's pixel data, so
/// a file cut short still has readable headers.
pub fn write_tiff(pages: &[PageSpec], endian: Endian) -> Vec<u8> {
    let mut out = Out::new(endian);
    for page in pages {
        out.page(page, None);
    }
    out.buf
}

/// The three-page SilverFast HDRi RAW layout: 16-bit RGB, an RGB thumbnail of
/// (width/3 × height/3), 16-bit grey IR.
///
/// Like the real files it is little-endian and uncompressed with one strip
/// per row, the first page carries the SilverFast XMP packet
/// ([`SILVERFAST_HDRI_XMP`]), and the pages are marked full image, reduced
/// image and "4" in the NewSubfileType tag.
pub fn hdri_raw(width: u32, height: u32) -> Vec<u8> {
    let per_row = |width, height, chan| PageSpec {
        strips: Strips::PerRow,
        ..PageSpec::new(width, height, Depth::U16, chan)
    };
    let image = PageSpec {
        xmp: Some(SILVERFAST_HDRI_XMP.to_string()),
        dpi: Some(300.0),
        software: Some("SilverFast 9.2.9".to_string()),
        ..per_row(width, height, Chan::Rgb)
    };
    let thumbnail = per_row((width / 3).max(1), (height / 3).max(1), Chan::Rgb);
    let infrared = PageSpec {
        dpi: Some(3200.0),
        ..per_row(width, height, Chan::Gray)
    };
    let mut out = Out::new(Endian::Little);
    out.page(&image, Some(0));
    out.page(&thumbnail, Some(1));
    out.page(&infrared, Some(4));
    out.buf
}

// TIFF field types.
const BYTE: u16 = 1;
const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const UNDEFINED: u16 = 7;

const TAG_STRIP_OFFSETS: u16 = 273;

/// One IFD entry; `data` is already in file byte order.
struct Field {
    tag: u16,
    typ: u16,
    count: u32,
    data: Vec<u8>,
}

impl Field {
    /// Bytes this field needs outside the IFD (values over 4 bytes live
    /// there, padded to a word boundary).
    fn outside_len(&self) -> usize {
        if self.data.len() <= 4 {
            0
        } else {
            self.data.len() + self.data.len() % 2
        }
    }
}

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).expect("fixture does not fit in a classic (4 GiB) TIFF")
}

struct Out {
    buf: Vec<u8>,
    big: bool,
    /// Where the offset of the next IFD has to be written.
    link_at: usize,
}

impl Out {
    fn new(endian: Endian) -> Self {
        let big = endian == Endian::Big;
        let mut out = Out {
            buf: Vec::new(),
            big,
            link_at: 4,
        };
        out.buf.extend(if big { b"MM" } else { b"II" });
        let magic = out.u16(42);
        out.buf.extend(magic);
        // Offset of the first IFD; stays 0 when there are no pages.
        out.buf.extend([0; 4]);
        out
    }

    fn u16(&self, v: u16) -> [u8; 2] {
        if self.big {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    }

    fn u32(&self, v: u32) -> [u8; 4] {
        if self.big {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    }

    fn shorts(&self, tag: u16, values: &[u16]) -> Field {
        Field {
            tag,
            typ: SHORT,
            count: to_u32(values.len()),
            data: values.iter().flat_map(|&v| self.u16(v)).collect(),
        }
    }

    fn longs(&self, tag: u16, values: &[u32]) -> Field {
        Field {
            tag,
            typ: LONG,
            count: to_u32(values.len()),
            data: values.iter().flat_map(|&v| self.u32(v)).collect(),
        }
    }

    fn rational(&self, tag: u16, value: f32) -> Field {
        let (num, den) = if value.fract() == 0.0 {
            (value as u32, 1)
        } else {
            ((f64::from(value) * 10_000.0).round() as u32, 10_000)
        };
        let mut data = self.u32(num).to_vec();
        data.extend(self.u32(den));
        Field {
            tag,
            typ: RATIONAL,
            count: 1,
            data,
        }
    }

    fn bytes(tag: u16, typ: u16, data: Vec<u8>) -> Field {
        Field {
            tag,
            typ,
            count: to_u32(data.len()),
            data,
        }
    }

    /// The pixel data of one page, one encoded buffer per strip.
    fn strips(&self, page: &PageSpec, rows_per_strip: u32) -> Vec<Vec<u8>> {
        let chans: u32 = match page.chan {
            Chan::Gray => 1,
            Chan::Rgb => 3,
        };
        let step = chans as usize;
        let mut strips = Vec::new();
        let mut y0 = 0;
        while y0 < page.height {
            let y1 = page.height.min(y0.saturating_add(rows_per_strip));
            let mut bytes = Vec::new();
            for y in y0..y1 {
                let mut row: Vec<u16> = (0..page.width)
                    .flat_map(|x| (0..chans).map(move |c| pattern(x, y, c, page.depth)))
                    .collect();
                if page.comp == Comp::LzwPredictor2 {
                    // Right to left, so each sample is differenced against
                    // the original value of its left neighbour.
                    for i in (step..row.len()).rev() {
                        row[i] = row[i].wrapping_sub(row[i - step]);
                    }
                }
                match page.depth {
                    // Truncation is the 8-bit wrap-around of the difference.
                    Depth::U8 => bytes.extend(row.iter().map(|&v| v as u8)),
                    Depth::U16 => bytes.extend(row.iter().flat_map(|&v| self.u16(v))),
                }
            }
            strips.push(match page.comp {
                Comp::None => bytes,
                Comp::Lzw | Comp::LzwPredictor2 => {
                    weezl::encode::Encoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
                        .encode(&bytes)
                        .expect("LZW encoding into memory cannot fail")
                }
            });
            y0 = y1;
        }
        strips
    }

    /// Appends one page: its IFD, then its tag data, then its strips.
    fn page(&mut self, page: &PageSpec, subfile_type: Option<u32>) {
        assert!(
            page.width > 0 && page.height > 0,
            "a fixture page needs at least one pixel"
        );
        let rows_per_strip = match page.strips {
            Strips::PerRow => 1,
            Strips::Single => page.height,
            Strips::Rows(n) => n.max(1),
        };
        let strips = self.strips(page, rows_per_strip);
        let bits: u16 = match page.depth {
            Depth::U8 => 8,
            Depth::U16 => 16,
        };
        let (photometric, chans): (u16, u16) = match page.chan {
            Chan::Gray => (1, 1), // BlackIsZero
            Chan::Rgb => (2, 3),
        };
        let compression: u16 = match page.comp {
            Comp::None => 1,
            Comp::Lzw | Comp::LzwPredictor2 => 5,
        };
        let byte_counts: Vec<u32> = strips.iter().map(|s| to_u32(s.len())).collect();

        // Tags in ascending order, as TIFF requires. The strip offsets are
        // filled in below, once the size of everything before them is known.
        let mut fields = Vec::new();
        if let Some(kind) = subfile_type {
            fields.push(self.longs(254, &[kind]));
        }
        fields.push(self.longs(256, &[page.width]));
        fields.push(self.longs(257, &[page.height]));
        fields.push(self.shorts(258, &vec![bits; usize::from(chans)]));
        fields.push(self.shorts(259, &[compression]));
        fields.push(self.shorts(262, &[photometric]));
        fields.push(self.longs(TAG_STRIP_OFFSETS, &vec![0; strips.len()]));
        fields.push(self.shorts(277, &[chans]));
        fields.push(self.longs(278, &[rows_per_strip]));
        fields.push(self.longs(279, &byte_counts));
        if let Some(dpi) = page.dpi {
            fields.push(self.rational(282, dpi));
            fields.push(self.rational(283, dpi));
        }
        fields.push(self.shorts(284, &[1])); // chunky
        if page.dpi.is_some() {
            fields.push(self.shorts(296, &[2])); // inch
        }
        if let Some(software) = &page.software {
            let mut text = software.clone().into_bytes();
            text.push(0);
            fields.push(Self::bytes(305, ASCII, text));
        }
        if page.comp == Comp::LzwPredictor2 {
            fields.push(self.shorts(317, &[2]));
        }
        if let Some(xmp) = &page.xmp {
            fields.push(Self::bytes(700, BYTE, xmp.clone().into_bytes()));
        }
        if let Some(icc) = &page.icc {
            fields.push(Self::bytes(34675, UNDEFINED, icc.clone()));
        }

        // Layout: IFD, tag data, strips.
        if self.buf.len() % 2 == 1 {
            self.buf.push(0);
        }
        let ifd_at = self.buf.len();
        let tag_data_at = ifd_at + 2 + fields.len() * 12 + 4;
        let pixels_at = tag_data_at + fields.iter().map(Field::outside_len).sum::<usize>();
        let mut at = pixels_at;
        let mut offsets = Vec::with_capacity(strips.len());
        for strip in &strips {
            offsets.push(to_u32(at));
            at += strip.len();
        }
        to_u32(at); // the whole page must be addressable
        let offsets = self.longs(TAG_STRIP_OFFSETS, &offsets);
        for field in &mut fields {
            if field.tag == TAG_STRIP_OFFSETS {
                field.data = offsets.data;
                break;
            }
        }

        // Link the previous IFD (or the header) to this one.
        let link = self.u32(to_u32(ifd_at));
        self.buf[self.link_at..self.link_at + 4].copy_from_slice(&link);

        let count = u16::try_from(fields.len()).expect("a handful of tags");
        let count = self.u16(count);
        self.buf.extend(count);
        let mut outside_at = tag_data_at;
        for field in &fields {
            let head = [self.u16(field.tag), self.u16(field.typ)].concat();
            self.buf.extend(head);
            let count = self.u32(field.count);
            self.buf.extend(count);
            if field.outside_len() == 0 {
                let mut inline = field.data.clone();
                inline.resize(4, 0);
                self.buf.extend(inline);
            } else {
                let offset = self.u32(to_u32(outside_at));
                self.buf.extend(offset);
                outside_at += field.outside_len();
            }
        }
        self.link_at = self.buf.len();
        self.buf.extend([0; 4]); // next IFD: none, until another page is added
        for field in &fields {
            if field.outside_len() != 0 {
                self.buf.extend(&field.data);
                if field.data.len() % 2 == 1 {
                    self.buf.push(0);
                }
            }
        }
        debug_assert_eq!(self.buf.len(), pixels_at);
        for strip in &strips {
            self.buf.extend(strip);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A deliberately separate, minimal TIFF walker: the tests must not
    /// reuse the writer's own layout code.
    struct Entry {
        typ: u16,
        count: u32,
        data: Vec<u8>,
    }

    struct Page {
        ifd_offset: usize,
        ifd_end: usize,
        tags: BTreeMap<u16, Entry>,
        big: bool,
    }

    fn rd16(b: &[u8], at: usize, big: bool) -> u16 {
        let a = [b[at], b[at + 1]];
        if big {
            u16::from_be_bytes(a)
        } else {
            u16::from_le_bytes(a)
        }
    }

    fn rd32(b: &[u8], at: usize, big: bool) -> u32 {
        let a = [b[at], b[at + 1], b[at + 2], b[at + 3]];
        if big {
            u32::from_be_bytes(a)
        } else {
            u32::from_le_bytes(a)
        }
    }

    fn type_size(typ: u16) -> usize {
        match typ {
            1 | 2 | 7 => 1,
            3 => 2,
            4 => 4,
            5 => 8,
            other => panic!("unexpected TIFF field type {other}"),
        }
    }

    fn walk(b: &[u8]) -> Vec<Page> {
        let big = match &b[0..4] {
            b"II*\0" => false,
            b"MM\0*" => true,
            other => panic!("bad header {other:?}"),
        };
        let mut pages = Vec::new();
        let mut off = rd32(b, 4, big) as usize;
        while off != 0 {
            assert!(pages.len() < 64, "IFD chain does not end");
            let n = rd16(b, off, big) as usize;
            let mut tags = BTreeMap::new();
            let mut last_tag = 0u16;
            for i in 0..n {
                let e = off + 2 + i * 12;
                let tag = rd16(b, e, big);
                assert!(tag > last_tag, "tags must be in ascending order");
                last_tag = tag;
                let typ = rd16(b, e + 2, big);
                let count = rd32(b, e + 4, big);
                let len = type_size(typ) * count as usize;
                let data = if len <= 4 {
                    b[e + 8..e + 8 + len].to_vec()
                } else {
                    let at = rd32(b, e + 8, big) as usize;
                    assert_eq!(at % 2, 0, "tag data must start on a word boundary");
                    b[at..at + len].to_vec()
                };
                tags.insert(tag, Entry { typ, count, data });
            }
            let ifd_end = off + 2 + n * 12 + 4;
            pages.push(Page {
                ifd_offset: off,
                ifd_end,
                tags,
                big,
            });
            off = rd32(b, ifd_end - 4, big) as usize;
        }
        pages
    }

    impl Page {
        /// SHORT or LONG values of a tag.
        fn ints(&self, tag: u16) -> Vec<u32> {
            let e = self
                .tags
                .get(&tag)
                .unwrap_or_else(|| panic!("tag {tag} missing"));
            (0..e.count as usize)
                .map(|i| match e.typ {
                    3 => rd16(&e.data, i * 2, self.big) as u32,
                    4 => rd32(&e.data, i * 4, self.big),
                    other => panic!("tag {tag} has non-integer type {other}"),
                })
                .collect()
        }

        fn int(&self, tag: u16) -> u32 {
            let v = self.ints(tag);
            assert_eq!(v.len(), 1, "tag {tag} should hold one value");
            v[0]
        }

        fn has(&self, tag: u16) -> bool {
            self.tags.contains_key(&tag)
        }

        fn bytes(&self, tag: u16) -> &[u8] {
            &self.tags.get(&tag).unwrap().data
        }

        fn strips<'a>(&self, file: &'a [u8]) -> Vec<&'a [u8]> {
            let offs = self.ints(273);
            let lens = self.ints(279);
            assert_eq!(offs.len(), lens.len());
            offs.iter()
                .zip(&lens)
                .map(|(&o, &l)| &file[o as usize..o as usize + l as usize])
                .collect()
        }

        /// Decodes the whole page back to samples, undoing LZW and predictor 2.
        fn samples(&self, file: &[u8]) -> Vec<u16> {
            let width = self.int(256) as usize;
            let spp = self.int(277) as usize;
            let bits = self.ints(258)[0];
            let compression = self.int(259);
            let predictor = if self.has(317) { self.int(317) } else { 1 };
            let mut out = Vec::new();
            for strip in self.strips(file) {
                let raw = match compression {
                    1 => strip.to_vec(),
                    5 => weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
                        .decode(strip)
                        .unwrap(),
                    other => panic!("unexpected compression {other}"),
                };
                let mut vals: Vec<u16> = match bits {
                    8 => raw.iter().map(|&v| v as u16).collect(),
                    16 => (0..raw.len() / 2)
                        .map(|i| rd16(&raw, i * 2, self.big))
                        .collect(),
                    other => panic!("unexpected bit depth {other}"),
                };
                if predictor == 2 {
                    let mask = if bits == 8 { 0xff } else { 0xffff };
                    for row in vals.chunks_mut(width * spp) {
                        for i in spp..row.len() {
                            row[i] = row[i].wrapping_add(row[i - spp]) & mask;
                        }
                    }
                }
                out.extend(vals);
            }
            out
        }
    }

    fn expected(width: u32, height: u32, chans: u32, depth: Depth) -> Vec<u16> {
        let mut v = Vec::new();
        for y in 0..height {
            for x in 0..width {
                for c in 0..chans {
                    v.push(pattern(x, y, c, depth));
                }
            }
        }
        v
    }

    fn rgb16(width: u32, height: u32) -> PageSpec {
        PageSpec::new(width, height, Depth::U16, Chan::Rgb)
    }

    #[test]
    fn pattern_follows_the_formula() {
        assert_eq!(pattern(0, 0, 0, Depth::U8), 0);
        assert_eq!(pattern(1, 0, 0, Depth::U8), 7);
        assert_eq!(pattern(0, 1, 0, Depth::U8), 13);
        assert_eq!(pattern(0, 0, 1, Depth::U8), 101);
        assert_eq!(pattern(40, 3, 2, Depth::U8), (280 + 39 + 202) % 251);
        assert_eq!(
            pattern(40, 3, 2, Depth::U16),
            ((280 + 39 + 202) % 251) * 257
        );
        assert_eq!(pattern(250 * 251 + 35, 0, 0, Depth::U16), 245 * 257);
        // The largest value fills the 16-bit range without overflowing it.
        assert_eq!(250u32 * 257, 64250);
        // Far outside any real image: must not overflow.
        let _ = pattern(u32::MAX, u32::MAX, u32::MAX, Depth::U16);
    }

    #[test]
    fn header_is_valid_for_both_endians() {
        let page = [rgb16(4, 3)];
        let le = write_tiff(&page, Endian::Little);
        let be = write_tiff(&page, Endian::Big);
        assert_eq!(&le[0..4], b"II*\0");
        assert_eq!(&be[0..4], b"MM\0*");
        assert_eq!(rd32(&le, 4, false), 8);
        assert_eq!(rd32(&be, 4, true), 8);
    }

    #[test]
    fn page_count_matches() {
        for n in 1..=5usize {
            let pages: Vec<PageSpec> = (0..n).map(|i| rgb16(4 + i as u32, 3)).collect();
            for endian in [Endian::Little, Endian::Big] {
                let file = write_tiff(&pages, endian);
                let found = walk(&file);
                assert_eq!(found.len(), n);
                for (i, p) in found.iter().enumerate() {
                    assert_eq!(p.int(256), 4 + i as u32);
                }
            }
        }
    }

    #[test]
    fn no_pages_gives_an_empty_chain() {
        let file = write_tiff(&[], Endian::Little);
        assert_eq!(&file[0..4], b"II*\0");
        assert_eq!(walk(&file).len(), 0);
    }

    #[test]
    fn uncompressed_single_strip_bytes_equal_pattern() {
        // 16-bit RGB, both byte orders.
        for (endian, big) in [(Endian::Little, false), (Endian::Big, true)] {
            let file = write_tiff(&[rgb16(5, 4)], endian);
            let pages = walk(&file);
            let strips = pages[0].strips(&file);
            assert_eq!(strips.len(), 1);
            let mut want = Vec::new();
            for v in expected(5, 4, 3, Depth::U16) {
                want.extend(if big {
                    v.to_be_bytes()
                } else {
                    v.to_le_bytes()
                });
            }
            assert_eq!(strips[0], &want[..]);
        }
        // 8-bit grey.
        let file = write_tiff(
            &[PageSpec::new(7, 3, Depth::U8, Chan::Gray)],
            Endian::Little,
        );
        let pages = walk(&file);
        let strips = pages[0].strips(&file);
        assert_eq!(strips.len(), 1);
        let want: Vec<u8> = expected(7, 3, 1, Depth::U8)
            .iter()
            .map(|&v| v as u8)
            .collect();
        assert_eq!(strips[0], &want[..]);
    }

    #[test]
    fn basic_tags_describe_the_page() {
        let file = write_tiff(
            &[rgb16(6, 5), PageSpec::new(9, 2, Depth::U8, Chan::Gray)],
            Endian::Big,
        );
        let pages = walk(&file);
        let rgb = &pages[0];
        assert_eq!(rgb.int(256), 6);
        assert_eq!(rgb.int(257), 5);
        assert_eq!(rgb.ints(258), vec![16, 16, 16]);
        assert_eq!(rgb.int(259), 1);
        assert_eq!(rgb.int(262), 2, "RGB photometric");
        assert_eq!(rgb.int(277), 3);
        assert_eq!(rgb.int(284), 1, "chunky planar configuration");
        assert!(!rgb.has(317), "no predictor tag without predictor");
        assert!(!rgb.has(700) && !rgb.has(34675) && !rgb.has(305) && !rgb.has(282));
        let gray = &pages[1];
        assert_eq!(gray.ints(258), vec![8]);
        assert_eq!(gray.int(262), 1, "BlackIsZero photometric");
        assert_eq!(gray.int(277), 1);
    }

    #[test]
    fn strip_layouts() {
        let cases = [
            (Strips::Single, 10u32, 1usize),
            (Strips::PerRow, 1, 10),
            (Strips::Rows(4), 4, 3),
            (Strips::Rows(10), 10, 1),
            (Strips::Rows(50), 50, 1),
        ];
        for (strips, rows_per_strip, count) in cases {
            let spec = PageSpec {
                strips,
                ..rgb16(3, 10)
            };
            let file = write_tiff(&[spec], Endian::Little);
            let pages = walk(&file);
            let p = &pages[0];
            assert_eq!(p.int(278), rows_per_strip, "{strips:?}");
            assert_eq!(p.ints(273).len(), count, "{strips:?}");
            assert_eq!(p.ints(279).len(), count, "{strips:?}");
            assert_eq!(p.samples(&file), expected(3, 10, 3, Depth::U16));
        }
        // Rows(4) over 10 rows: 4 + 4 + 2 rows of 3 px × 3 ch × 2 bytes.
        let spec = PageSpec {
            strips: Strips::Rows(4),
            ..rgb16(3, 10)
        };
        let file = write_tiff(&[spec], Endian::Little);
        assert_eq!(walk(&file)[0].ints(279), vec![72, 72, 36]);
    }

    #[test]
    fn every_layout_decodes_back_to_the_pattern() {
        for endian in [Endian::Little, Endian::Big] {
            for depth in [Depth::U8, Depth::U16] {
                for chan in [Chan::Gray, Chan::Rgb] {
                    for strips in [Strips::PerRow, Strips::Single, Strips::Rows(3)] {
                        for comp in [Comp::None, Comp::Lzw, Comp::LzwPredictor2] {
                            let spec = PageSpec {
                                strips,
                                comp,
                                ..PageSpec::new(33, 17, depth, chan)
                            };
                            let file = write_tiff(&[spec], endian);
                            let pages = walk(&file);
                            let p = &pages[0];
                            let what = format!("{endian:?} {depth:?} {chan:?} {strips:?} {comp:?}");
                            let (code, predictor) = match comp {
                                Comp::None => (1, None),
                                Comp::Lzw => (5, None),
                                Comp::LzwPredictor2 => (5, Some(2)),
                            };
                            assert_eq!(p.int(259), code, "{what}");
                            assert_eq!(p.has(317).then(|| p.int(317)), predictor, "{what}");
                            let chans = if chan == Chan::Rgb { 3 } else { 1 };
                            assert_eq!(p.samples(&file), expected(33, 17, chans, depth), "{what}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn predictor_two_really_differences_the_samples() {
        // One row, so the LZW payload decodes to the differenced row itself.
        let spec = PageSpec {
            comp: Comp::LzwPredictor2,
            ..rgb16(4, 1)
        };
        let file = write_tiff(&[spec], Endian::Big);
        let pages = walk(&file);
        let raw = weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
            .decode(pages[0].strips(&file)[0])
            .unwrap();
        let got: Vec<u16> = (0..12).map(|i| rd16(&raw, i * 2, true)).collect();
        let plain = expected(4, 1, 3, Depth::U16);
        let mut want = plain.clone();
        for i in 3..12 {
            want[i] = plain[i].wrapping_sub(plain[i - 3]);
        }
        assert_eq!(got, want);
        assert_ne!(got, plain);
    }

    #[test]
    fn metadata_tags_are_written() {
        let icc: Vec<u8> = (0..=255u8).cycle().take(601).collect();
        let xmp = "<x:xmpmeta>caf\u{e9}</x:xmpmeta>".to_string();
        let spec = PageSpec {
            icc: Some(icc.clone()),
            xmp: Some(xmp.clone()),
            dpi: Some(300.0),
            software: Some("SilverFast 9.2.6".to_string()),
            ..rgb16(4, 4)
        };
        for endian in [Endian::Little, Endian::Big] {
            let file = write_tiff(std::slice::from_ref(&spec), endian);
            let pages = walk(&file);
            let p = &pages[0];
            assert_eq!(p.tags[&34675].typ, 7, "ICC is UNDEFINED");
            assert_eq!(p.bytes(34675), &icc[..]);
            assert_eq!(p.tags[&700].typ, 1, "XMP is BYTE");
            assert_eq!(p.bytes(700), xmp.as_bytes());
            assert_eq!(p.tags[&305].typ, 2, "software is ASCII");
            assert_eq!(p.bytes(305), b"SilverFast 9.2.6\0");
            for tag in [282, 283] {
                let e = &p.tags[&tag];
                assert_eq!((e.typ, e.count), (5, 1));
                let num = rd32(&e.data, 0, p.big) as f64;
                let den = rd32(&e.data, 4, p.big) as f64;
                assert_eq!(num / den, 300.0);
            }
            assert_eq!(p.int(296), 2, "resolution unit is inch");
            assert_eq!(p.samples(&file), expected(4, 4, 3, Depth::U16));
        }
    }

    #[test]
    fn fractional_dpi_survives() {
        let spec = PageSpec {
            dpi: Some(72.5),
            ..rgb16(2, 2)
        };
        let file = write_tiff(&[spec], Endian::Little);
        let pages = walk(&file);
        let e = &pages[0].tags[&282];
        let value = rd32(&e.data, 0, false) as f64 / rd32(&e.data, 4, false) as f64;
        assert!((value - 72.5).abs() < 1e-6);
    }

    #[test]
    fn large_xmp_is_written_whole() {
        let xmp = "x".repeat(2 << 20);
        let spec = PageSpec {
            xmp: Some(xmp.clone()),
            ..rgb16(2, 2)
        };
        let file = write_tiff(&[spec], Endian::Little);
        let pages = walk(&file);
        assert_eq!(pages[0].bytes(700).len(), xmp.len());
    }

    #[test]
    fn every_ifd_comes_before_its_pixel_data() {
        let spec = PageSpec {
            strips: Strips::PerRow,
            xmp: Some("some xmp".to_string()),
            icc: Some(vec![1, 2, 3, 4, 5, 6, 7]),
            software: Some("odd".to_string()),
            dpi: Some(300.0),
            ..rgb16(5, 6)
        };
        let file = write_tiff(&[spec.clone(), spec.clone(), spec], Endian::Little);
        let pages = walk(&file);
        assert_eq!(pages.len(), 3);
        let mut previous_end = 8usize;
        for p in &pages {
            assert!(p.ifd_offset >= previous_end);
            assert_eq!(p.ifd_offset % 2, 0, "IFDs start on a word boundary");
            let first_pixel = *p.ints(273).iter().min().unwrap() as usize;
            assert!(p.ifd_end <= first_pixel);
            // Cutting the file at the first pixel byte loses no header: every
            // out-of-line tag value of this page lies before it.
            let cut = &file[..first_pixel];
            let again = walk_one(cut, p.ifd_offset);
            assert_eq!(again, p.tags.keys().copied().collect::<Vec<_>>());
            let offs = p.ints(273);
            let lens = p.ints(279);
            previous_end = (offs[offs.len() - 1] + lens[lens.len() - 1]) as usize;
            // Strips are laid out one after another, in order.
            for i in 1..offs.len() {
                assert_eq!(offs[i], offs[i - 1] + lens[i - 1]);
            }
        }
        assert_eq!(previous_end, file.len());
    }

    /// Reads the IFD at `off` from a possibly truncated file and returns its
    /// tag numbers, panicking if any tag value lies beyond the end.
    fn walk_one(b: &[u8], off: usize) -> Vec<u16> {
        let n = rd16(b, off, false) as usize;
        (0..n)
            .map(|i| {
                let e = off + 2 + i * 12;
                let len = type_size(rd16(b, e + 2, false)) * rd32(b, e + 4, false) as usize;
                if len > 4 {
                    let at = rd32(b, e + 8, false) as usize;
                    assert!(at + len <= b.len(), "tag value lies after pixel data");
                }
                rd16(b, e, false)
            })
            .collect()
    }

    #[test]
    fn output_is_deterministic() {
        let spec = PageSpec {
            comp: Comp::LzwPredictor2,
            strips: Strips::Rows(5),
            ..rgb16(40, 30)
        };
        let a = write_tiff(std::slice::from_ref(&spec), Endian::Little);
        let b = write_tiff(&[spec], Endian::Little);
        assert_eq!(a, b);
        assert_eq!(hdri_raw(64, 48), hdri_raw(64, 48));
    }

    #[test]
    fn hdri_raw_has_the_silverfast_layout() {
        let file = hdri_raw(64, 48);
        assert_eq!(&file[0..4], b"II*\0");
        let pages = walk(&file);
        assert_eq!(pages.len(), 3);

        let image = &pages[0];
        assert_eq!((image.int(256), image.int(257)), (64, 48));
        assert_eq!(image.ints(258), vec![16, 16, 16]);
        assert_eq!(image.int(262), 2);
        assert_eq!(image.int(259), 1, "uncompressed, like the real file");
        assert_eq!(image.int(278), 1, "one strip per row, like the real file");
        assert_eq!(image.ints(273).len(), 48);
        assert_eq!(image.int(254), 0);
        assert_eq!(image.bytes(700), SILVERFAST_HDRI_XMP.as_bytes());
        assert!(image.bytes(305).starts_with(b"SilverFast"));
        assert!(image.has(282));
        assert_eq!(image.samples(&file), expected(64, 48, 3, Depth::U16));

        let thumb = &pages[1];
        assert_eq!((thumb.int(256), thumb.int(257)), (21, 16));
        assert_eq!(thumb.ints(258), vec![16, 16, 16]);
        assert_eq!(thumb.int(262), 2);
        assert_eq!(thumb.int(254), 1, "reduced-resolution page");
        assert!(!thumb.has(700));
        assert_eq!(thumb.samples(&file), expected(21, 16, 3, Depth::U16));

        let ir = &pages[2];
        assert_eq!((ir.int(256), ir.int(257)), (64, 48));
        assert_eq!(ir.ints(258), vec![16]);
        assert_eq!(ir.int(277), 1);
        assert_eq!(ir.int(262), 1, "BlackIsZero");
        assert_eq!(
            ir.int(254),
            4,
            "what SilverFast writes for the infrared page"
        );
        assert!(!ir.has(700));
        assert_eq!(ir.samples(&file), expected(64, 48, 1, Depth::U16));
    }

    #[test]
    fn hdri_raw_thumbnail_is_never_empty() {
        let pages_of = |w, h| {
            let file = hdri_raw(w, h);
            walk(&file)
                .iter()
                .map(|p| (p.int(256), p.int(257)))
                .collect::<Vec<_>>()
        };
        assert_eq!(pages_of(2, 1), vec![(2, 1), (1, 1), (2, 1)]);
    }

    #[test]
    fn embedded_xmp_has_the_silverfast_shape_and_nothing_personal() {
        let x = SILVERFAST_HDRI_XMP;
        assert!(x.starts_with("<?xpacket begin="));
        assert!(x.contains("xmlns:Silverfast=\"LSI/\""));
        assert!(x.contains("Silverfast:Negative=\"Yes\""));
        assert!(x.contains("Silverfast:HDRScan=\"Yes\""));
        assert!(x.contains("Silverfast:Gamma=\"1\""));
        assert!(x.contains("Silverfast:FilmType=\"&lt;Standard&gt;\""));
        // The traps a careless parser falls into are kept on purpose.
        assert!(x.contains("Silverfast:GammaMakernotes="));
        assert!(x.contains("&lt;FilmType&gt;%3cStandard%3e&lt;/FilmType&gt;"));
        assert!(x.contains("&lt;GammaOut&gt;"));
        for word in ["/Users", "C:\\", "C%3a", "File created on"] {
            assert!(!x.contains(word), "{word} should have been trimmed");
        }
    }

    /// The golden file in `pe-io` is written by other software (see
    /// `make_golden.py` next to it). Checking it here proves that file is
    /// what it claims to be, and that an independent LZW + predictor encoder
    /// agrees with this crate about what the pattern looks like on disk.
    #[test]
    fn golden_from_other_software_holds_the_pattern() {
        let file = include_bytes!("../../pe-io/tests/data/golden_lzw_pred2_u16.tif");
        let pages = walk(file);
        assert_eq!(pages.len(), 1);
        let p = &pages[0];
        assert_eq!((p.int(256), p.int(257)), (16, 8));
        assert_eq!(p.ints(258), vec![16, 16, 16]);
        assert_eq!(p.int(259), 5, "LZW");
        assert_eq!(p.int(317), 2, "horizontal predictor");
        assert_eq!(p.int(262), 2);
        assert_eq!(p.samples(file), expected(16, 8, 3, Depth::U16));
    }
}
