//! One scan's thumbnail (plan, Task 15): the edited look from its edits
//! file if it has one, else a quick look at the scan itself, kept in the
//! app's cache so the next time is instant.

use pe_color::IccProfile;
use pe_engine::{
    EditDoc, EngineError, ScanType, classify, open_to_rewrite_without_following,
    open_without_waiting_or_following, peek_meta, quick_preview, resolve_input_profile,
};
use pe_io::{Channels, IoError, JpegWriteOpts, write_jpeg};
use pe_sidecar::{load_preview, sidecar_path};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// A stored JPEG (a preview in an edits file, or a cached thumbnail) larger
/// than this on either side, or in bytes, is not decoded at all (B5).
const MAX_JPEG_SIDE: usize = 2048;
const MAX_JPEG_BYTES: usize = 4 << 20;

/// The longer side of a thumbnail, in pixels.
pub const THUMB_LONG_EDGE: u32 = 256;

/// A thumbnail, or why there is none.
#[derive(Clone, Debug, PartialEq)]
pub enum Thumb {
    Ready {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        /// A raw negative with no saved conversion yet (call C14): the
        /// strip marks it "not yet converted". A conversion Auto could not
        /// work out is still a saved conversion (the plain default), and
        /// an Auto that was dropped saved none.
        unconverted: bool,
    },
    /// Drawn as a grey tile with the file's name.
    Unreadable,
    /// Another large file is being read: try again later. Never cached
    /// (R3-M1).
    Busy,
}

/// What a cached thumbnail was made from: the scan's path, length and
/// modified time, and its edits file's modified time. An entry is only
/// used while this is still the same.
pub fn thumb_validity(
    path: &Path,
    len: u64,
    modified: SystemTime,
    sidecar_modified: Option<SystemTime>,
) -> [u8; 32] {
    let nanos = |t: SystemTime| {
        t.duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    };
    let mut hasher = blake3::Hasher::new();
    hasher.update(path.as_os_str().as_encoded_bytes());
    hasher.update(&len.to_le_bytes());
    hasher.update(&nanos(modified).to_le_bytes());
    match sidecar_modified {
        Some(t) => hasher.update(&[1]).update(&nanos(t).to_le_bytes()),
        None => hasher.update(&[0]),
    };
    *hasher.finalize().as_bytes()
}

/// Makes the thumbnail of the scan at `path`, using and filling the cache
/// in `cache_dir`. For the worker: reads files.
pub fn make_thumb(path: &Path, cache_dir: &Path) -> Thumb {
    let Ok(stat) = fs::metadata(path) else {
        return Thumb::Unreadable;
    };
    let sidecar = sidecar_path(path);
    let sidecar_modified = fs::metadata(&sidecar).and_then(|m| m.modified()).ok();
    let modified = stat.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let validity = thumb_validity(path, stat.len(), modified, sidecar_modified);
    let cached = entry_file(cache_dir, path);

    // Made before: the scan and its edits file are as they were then.
    if let Some(thumb) = lookup(&cached, &validity) {
        return thumb;
    }
    // The edited look, from the edits file.
    let from_edits = sidecar_modified
        .and_then(|_| load_preview(&sidecar))
        .and_then(|bytes| decode_checked(&bytes))
        .map(|thumb| thumb.marked(edits_without_conversion(&sidecar).unwrap_or(false)));
    let thumb = match from_edits {
        Some(thumb) => thumb,
        // The scan as it is. Edits with no preview still say whether a
        // conversion is stored: the mark follows them, not the scan alone.
        None => match from_scan(path) {
            Ok(thumb) => match sidecar_modified.and_then(|_| edits_without_conversion(&sidecar)) {
                Some(mark) => thumb.marked(mark),
                None => thumb,
            },
            Err(EngineError::Io(IoError::Busy)) => return Thumb::Busy,
            Err(_) => return Thumb::Unreadable,
        },
    };
    let thumb = shrink(thumb);
    // A cache that can't be written only costs time next time.
    let _ = store(&cached, &validity, &thumb);
    thumb
}

impl Thumb {
    /// This thumbnail, marked "not yet converted" or not.
    fn marked(self, mark: bool) -> Thumb {
        match self {
            Thumb::Ready {
                width,
                height,
                rgba,
                ..
            } => Thumb::Ready {
                width,
                height,
                rgba,
                unconverted: mark,
            },
            other => other,
        }
    }
}

/// Whether the edits file at `sidecar` is for a raw negative that has no
/// conversion yet (`Some(true)`): a stage 2 file, or one saved between a change of scan
/// type and Auto's answer. `None` for a file that can't be read. A conversion Auto could not work out is a saved conversion.
fn edits_without_conversion(sidecar: &Path) -> Option<bool> {
    match pe_sidecar::load(sidecar) {
        Ok(pe_sidecar::Loaded::Ok(edits)) => {
            let doc = edits.current_doc();
            Some(doc.is_raw_negative() && doc.conversion.is_none())
        }
        _ => None,
    }
}

/// The one cache file of the scan at `path`: named from the path alone, so
/// a new look replaces the old one in the same file. The folder is new
/// (`thumbs2`); the old `thumbs` one is never read, written or removed.
fn entry_file(cache_dir: &Path, path: &Path) -> PathBuf {
    let hash = blake3::hash(path.as_os_str().as_encoded_bytes());
    cache_dir
        .join("thumbs2")
        .join(format!("{}.thumb", &hash.to_hex()[..32]))
}

/// Every entry starts with these bytes.
const MAGIC: [u8; 8] = *b"PEThumb\n";
/// Bumped if the layout after the magic ever changes.
const VERSION: u32 = 2;
/// Magic, version, the "not yet converted" flag, validity key, body
/// checksum.
const HEADER_LEN: usize = 8 + 4 + 1 + 32 + 32;

/// The JPEG of the entry at `file`, if the entry is whole and was made
/// from `validity`. Anything else (missing, a link, short, torn, another
/// version, another look) is a miss.
fn read_entry(file: &Path, validity: &[u8; 32]) -> Option<(bool, Vec<u8>)> {
    let handle = open_without_waiting_or_following(file).ok()?;
    let meta = handle.metadata().ok()?;
    let most = (HEADER_LEN + MAX_JPEG_BYTES) as u64;
    if !meta.is_file() || meta.len() > most {
        return None;
    }
    let mut bytes = Vec::new();
    handle.take(most + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() < HEADER_LEN || bytes[..8] != MAGIC {
        return None;
    }
    if bytes[8..12] != VERSION.to_le_bytes() || bytes[13..45] != validity[..] {
        return None;
    }
    let (header, body) = bytes.split_at(HEADER_LEN);
    if header[45..] != *blake3::hash(body).as_bytes() {
        return None;
    }
    Some((header[12] == 1, body.to_vec()))
}

/// The cached thumbnail at `file`, if it is a good one for `validity`.
fn lookup(file: &Path, validity: &[u8; 32]) -> Option<Thumb> {
    let (unconverted, jpeg) = read_entry(file, validity)?;
    decode_checked(&jpeg).map(|thumb| thumb.marked(unconverted))
}

/// Puts `jpeg` in the entry at `file`, made from `validity`.
///
/// A new entry is made with `create_new`. One already there is opened
/// without following a link, and rewritten in place only if it begins like
/// one of ours (or is empty, zero-filled at the start, or cut short
/// inside our first bytes): a file
/// that isn't ours is left as it is and the store fails. Nothing is
/// renamed or removed; a write cut short leaves a torn entry, which the
/// checksum turns into a miss next time. Two writers at once (the worker
/// never runs two jobs for one scan, but two copies of the app could) may
/// mix their bytes the same way: the result fails the checksum, or the
/// key, and is made again.
fn write_entry(
    file: &Path,
    validity: &[u8; 32],
    unconverted: bool,
    jpeg: &[u8],
) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut data = Vec::with_capacity(HEADER_LEN + jpeg.len());
    data.extend_from_slice(&MAGIC);
    data.extend_from_slice(&VERSION.to_le_bytes());
    data.push(u8::from(unconverted));
    data.extend_from_slice(validity);
    data.extend_from_slice(blake3::hash(jpeg).as_bytes());
    data.extend_from_slice(jpeg);

    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
    {
        Ok(mut new) => return new.write_all(&data),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let mut old = open_to_rewrite_without_following(file)?;
    let mut start = Vec::new();
    (&mut old)
        .take(MAGIC.len() as u64)
        .read_to_end(&mut start)?;
    // Ours: empty, cut short inside the magic, or zero-filled at the start
    // (left so by a power cut after the file was sized, before data landed).
    let ours = MAGIC.starts_with(&start) || start.iter().all(|&b| b == 0);
    if !ours {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "not a thumbnail entry of ours",
        ));
    }
    old.seek(SeekFrom::Start(0))?;
    old.set_len(0)?;
    old.write_all(&data)
}

/// A quick look at the scan, read with the profile it would open with.
fn from_scan(path: &Path) -> Result<Thumb, EngineError> {
    let (page, meta) = peek_meta(path)?;
    let doc = EditDoc {
        film: classify(&meta, page.channels, None),
        ..EditDoc::default()
    };
    let profile = match resolve_input_profile(&meta, page.channels, &doc) {
        Ok((profile, _)) => profile,
        Err(_) if page.channels == Channels::Gray => IccProfile::gray_gamma22(),
        Err(_) => IccProfile::srgb(),
    };
    // Twice the size wanted, so the last step down averages pixels.
    let (width, height, rgba) = quick_preview(path, &profile, 2 * THUMB_LONG_EDGE)?;
    // A raw negative with no edits has no conversion yet.
    Ok(Thumb::Ready {
        width,
        height,
        rgba,
        unconverted: doc.film.scan_type == ScanType::RawNegative,
    })
}

/// Decodes a stored JPEG, after reading its header: one over
/// [`MAX_JPEG_SIDE`] on a side, or [`MAX_JPEG_BYTES`] long, is refused
/// without being decoded (B5).
fn decode_checked(bytes: &[u8]) -> Option<Thumb> {
    if bytes.len() > MAX_JPEG_BYTES {
        return None;
    }
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    let (w, h) = decoder.dimensions()?;
    if w == 0 || h == 0 || w > MAX_JPEG_SIDE || h > MAX_JPEG_SIDE {
        return None;
    }
    #[cfg(test)]
    DECODES.with(|n| n.set(n.get() + 1));
    let rgba = decoder.decode().ok()?;
    (rgba.len() == w * h * 4).then_some(Thumb::Ready {
        width: w as u32,
        height: h as u32,
        rgba,
        unconverted: false,
    })
}

/// No longer than [`THUMB_LONG_EDGE`] on its longer side: each pixel the
/// average of the ones it covers. A smaller picture is kept as it is.
fn shrink(thumb: Thumb) -> Thumb {
    let Thumb::Ready {
        width,
        height,
        rgba,
        unconverted,
    } = thumb
    else {
        return thumb;
    };
    let long = width.max(height);
    if long <= THUMB_LONG_EDGE {
        return Thumb::Ready {
            width,
            height,
            rgba,
            unconverted,
        };
    }
    let scale = f64::from(THUMB_LONG_EDGE) / f64::from(long);
    let to = |n: u32| ((f64::from(n) * scale).round() as u32).max(1);
    let (tw, th) = (to(width), to(height));
    let mut out = Vec::with_capacity(tw as usize * th as usize * 4);
    let span = |i: u32, from: u32, to: u32| {
        let a = (u64::from(i) * u64::from(from) / u64::from(to)) as u32;
        let b = ((u64::from(i) + 1) * u64::from(from)).div_ceil(u64::from(to)) as u32;
        a..b.max(a + 1).min(from)
    };
    for ty in 0..th {
        let rows = span(ty, height, th);
        for tx in 0..tw {
            let cols = span(tx, width, tw);
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for y in rows.clone() {
                for x in cols.clone() {
                    let at = (y as usize * width as usize + x as usize) * 4;
                    for (s, v) in sum.iter_mut().zip(&rgba[at..at + 4]) {
                        *s += u32::from(*v);
                    }
                    n += 1;
                }
            }
            out.extend(sum.map(|s| ((s + n / 2) / n.max(1)) as u8));
        }
    }
    Thumb::Ready {
        width: tw,
        height: th,
        rgba: out,
        unconverted,
    }
}

/// Keeps `thumb` in the cache entry at `file`.
fn store(file: &Path, validity: &[u8; 32], thumb: &Thumb) -> std::io::Result<()> {
    let Thumb::Ready {
        width,
        height,
        rgba,
        unconverted,
    } = thumb
    else {
        return Ok(());
    };
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[r, g, b, _]| [*r, *g, *b])
        .collect();
    let mut jpeg = Vec::new();
    let opts = JpegWriteOpts {
        width: *width,
        height: *height,
        quality: 85,
        icc: Vec::new(),
        ppi: None,
        meta: None,
    };
    write_jpeg(&mut jpeg, opts, &rgb).map_err(std::io::Error::other)?;
    write_entry(file, validity, *unconverted, &jpeg)
}

#[cfg(test)]
thread_local! {
    /// How many JPEGs this thread has decoded to pixels.
    static DECODES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn decodes() -> u64 {
    DECODES.with(std::cell::Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::{EditDoc, Fingerprint};
    use pe_sidecar::{Sidecar, sidecar_path};
    use pe_testkit::{Chan, Depth, Endian, PageSpec, hdri_raw, write_tiff};
    use std::fs;
    use std::time::Duration;

    fn size(thumb: &Thumb) -> (u32, u32) {
        match thumb {
            Thumb::Ready {
                width,
                height,
                rgba,
                ..
            } => {
                assert_eq!(rgba.len(), *width as usize * *height as usize * 4);
                (*width, *height)
            }
            other => panic!("{other:?}"),
        }
    }

    fn near(got: (u32, u32), want: (u32, u32)) -> bool {
        got.0.abs_diff(want.0) <= 1 && got.1.abs_diff(want.1) <= 1
    }

    fn rgb_scan(dir: &Path, name: &str, w: u32, h: u32) -> std::path::PathBuf {
        let path = dir.join(name);
        let page = PageSpec::new(w, h, Depth::U8, Chan::Rgb);
        fs::write(&path, write_tiff(&[page], Endian::Little)).unwrap();
        path
    }

    /// A JPEG of `w` × `h` in one colour.
    fn solid_jpeg(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let pixels: Vec<u8> = (0..w * h).flat_map(|_| rgb).collect();
        let mut out = Vec::new();
        let opts = pe_io::JpegWriteOpts {
            width: w,
            height: h,
            quality: 90,
            icc: Vec::new(),
            ppi: None,
            meta: None,
        };
        pe_io::write_jpeg(&mut out, opts, &pixels).unwrap();
        out
    }

    fn with_preview(scan: &Path, preview: &[u8]) {
        let fingerprint = Fingerprint {
            file_len: 0,
            width: 1,
            height: 1,
            sample_hash: String::new(),
        };
        let sidecar = Sidecar::new(fingerprint, EditDoc::default());
        pe_sidecar::save(&sidecar_path(scan), &sidecar, Some(preview)).unwrap();
    }

    fn unconverted(thumb: &Thumb) -> bool {
        match thumb {
            Thumb::Ready { unconverted, .. } => *unconverted,
            other => panic!("{other:?}"),
        }
    }

    fn raw_edits(scan: &Path, conversion: Option<pe_engine::Conversion>) {
        let mut doc = EditDoc::default();
        doc.film.scan_type = pe_engine::ScanType::RawNegative;
        doc.conversion = conversion;
        let fingerprint = Fingerprint {
            file_len: 0,
            width: 1,
            height: 1,
            sample_hash: String::new(),
        };
        let sidecar = Sidecar::new(fingerprint, doc);
        let preview = solid_jpeg(300, 200, [10, 100, 10]);
        pe_sidecar::save(&sidecar_path(scan), &sidecar, Some(&preview)).unwrap();
    }

    /// As `raw_edits`, but the edits file holds no preview.
    fn raw_edits_without_preview(scan: &Path, conversion: Option<pe_engine::Conversion>) {
        let mut doc = EditDoc::default();
        doc.film.scan_type = pe_engine::ScanType::RawNegative;
        doc.conversion = conversion;
        let fingerprint = Fingerprint {
            file_len: 0,
            width: 1,
            height: 1,
            sample_hash: String::new(),
        };
        pe_sidecar::save(&sidecar_path(scan), &Sidecar::new(fingerprint, doc), None).unwrap();
    }

    /// M4: edits that hold a conversion but no preview do not mark the
    /// thumbnail made from the scan "not yet converted".
    #[test]
    fn a_stored_conversion_without_a_preview_is_not_marked() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let done = dir.path().join("done.tif");
        fs::write(&done, hdri_raw(300, 212)).unwrap();
        raw_edits_without_preview(&done, Some(pe_engine::Conversion::default()));
        assert!(!unconverted(&make_thumb(&done, cache.path())));
        let waiting = dir.path().join("waiting.tif");
        fs::write(&waiting, hdri_raw(300, 214)).unwrap();
        raw_edits_without_preview(&waiting, None);
        assert!(unconverted(&make_thumb(&waiting, cache.path())));
    }

    /// Call C14: a raw negative is marked "not yet converted" until it
    /// has a saved conversion; a failed Auto (the plain default
    /// conversion) is a saved conversion, a dropped one saved none.
    #[test]
    fn a_raw_negative_is_marked_until_it_has_a_saved_conversion() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        // No edits: the negative as scanned.
        let raw = dir.path().join("raw.tif");
        fs::write(&raw, hdri_raw(300, 210)).unwrap();
        assert!(unconverted(&make_thumb(&raw, cache.path())));
        // From the cache the mark stays.
        assert!(unconverted(&make_thumb(&raw, cache.path())));
        // A developed scan is never marked.
        let plain = rgb_scan(dir.path(), "plain.tif", 600, 400);
        assert!(!unconverted(&make_thumb(&plain, cache.path())));
        // Edits with no conversion (stage 2's, or Auto dropped): marked,
        // from the stored preview, and again from the cache.
        let old = rgb_scan(dir.path(), "old.tif", 610, 400);
        raw_edits(&old, None);
        assert!(unconverted(&make_thumb(&old, cache.path())));
        assert!(unconverted(&make_thumb(&old, cache.path())));
        // A saved conversion, even Auto's failure: its preview, unmarked.
        let done = rgb_scan(dir.path(), "done.tif", 620, 400);
        raw_edits(&done, Some(pe_engine::Conversion::default()));
        assert!(!unconverted(&make_thumb(&done, cache.path())));
        assert!(!unconverted(&make_thumb(&done, cache.path())));
    }

    #[test]
    fn thumb_from_thumbnail_page() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let path = dir.path().join("raw.tif");
        // A thumbnail page of 400 × 266.
        fs::write(&path, hdri_raw(1200, 800)).unwrap();
        let got = size(&make_thumb(&path, cache.path()));
        assert!(near(got, (256, 170)), "{got:?}");

        // A thumbnail page smaller than a thumbnail is not enlarged.
        let small = dir.path().join("small.tif");
        fs::write(&small, hdri_raw(300, 210)).unwrap();
        assert_eq!(size(&make_thumb(&small, cache.path())), (100, 70));
    }

    #[test]
    fn thumb_from_subsampled_image() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let path = rgb_scan(dir.path(), "big.tif", 4000, 3000);
        let got = size(&make_thumb(&path, cache.path()));
        assert!(near(got, (256, 192)), "{got:?}");
    }

    #[test]
    fn thumb_prefers_sidecar_preview() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let path = rgb_scan(dir.path(), "a.tif", 600, 400);
        with_preview(&path, &solid_jpeg(300, 200, [220, 10, 10]));
        let Thumb::Ready {
            width,
            height,
            rgba,
            ..
        } = make_thumb(&path, cache.path())
        else {
            panic!("no thumbnail");
        };
        assert_eq!((width, height), (256, 171));
        let middle = (height as usize / 2 * width as usize + width as usize / 2) * 4;
        let px = &rgba[middle..middle + 4];
        assert!(px[0] > 190 && px[1] < 50 && px[2] < 50, "{px:?}");
    }

    #[test]
    fn unreadable_file_gets_placeholder() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty.tif");
        fs::write(&empty, b"").unwrap();
        assert_eq!(make_thumb(&empty, cache.path()), Thumb::Unreadable);

        // An RGB page marked as CMYK (photometric 5).
        let mut bytes = write_tiff(
            &[PageSpec::new(64, 48, Depth::U8, Chan::Rgb)],
            Endian::Little,
        );
        let entry = [0x06, 0x01, 0x03, 0x00, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00];
        let at = bytes.windows(entry.len()).position(|w| w == entry).unwrap();
        bytes[at + 8] = 5;
        let cmyk = dir.path().join("cmyk.tif");
        fs::write(&cmyk, bytes).unwrap();
        assert_eq!(make_thumb(&cmyk, cache.path()), Thumb::Unreadable);
        assert_eq!(
            make_thumb(&dir.path().join("missing.tif"), cache.path()),
            Thumb::Unreadable
        );
    }

    #[test]
    fn validity_changes_with_sidecar_mtime() {
        let path = Path::new("/scans/a.tif");
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let later = t + Duration::from_secs(1);
        let key = thumb_validity(path, 10, t, None);
        assert_eq!(key, thumb_validity(path, 10, t, None));
        assert_ne!(key, thumb_validity(path, 10, t, Some(t)));
        assert_ne!(
            thumb_validity(path, 10, t, Some(t)),
            thumb_validity(path, 10, t, Some(later))
        );
        assert_ne!(key, thumb_validity(path, 11, t, None));
        assert_ne!(key, thumb_validity(path, 10, later, None));
        assert_ne!(key, thumb_validity(Path::new("/scans/b.tif"), 10, t, None));
    }

    #[test]
    fn oversized_preview_is_not_decoded() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let path = rgb_scan(dir.path(), "a.tif", 600, 400);
        // A real JPEG whose header claims 30,000 × 30,000.
        let mut huge = solid_jpeg(16, 16, [0, 200, 0]);
        let sof = huge.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        huge[sof + 5..sof + 9].copy_from_slice(&[0x75, 0x30, 0x75, 0x30]);
        with_preview(&path, &huge);

        let before = decodes();
        // The scan's own look is used instead: not green.
        let Thumb::Ready { rgba, .. } = make_thumb(&path, cache.path()) else {
            panic!("no thumbnail");
        };
        assert_eq!(decodes(), before, "the oversized preview was decoded");
        assert!(!(rgba[1] > 150 && rgba[0] < 60), "{:?}", &rgba[..4]);
    }

    #[test]
    fn a_cached_thumbnail_is_used_again() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let path = rgb_scan(dir.path(), "a.tif", 900, 600);
        let first = make_thumb(&path, cache.path());
        assert!(matches!(first, Thumb::Ready { .. }));
        // The scan can no longer be read, but its thumbnail is cached.
        let stamp = fs::metadata(&path).unwrap().modified().unwrap();
        let len = fs::metadata(&path).unwrap().len();
        let mut garbage = vec![0u8; len as usize];
        garbage[0] = b'?';
        fs::write(&path, garbage).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        let again = make_thumb(&path, cache.path());
        assert_eq!(size(&again), size(&first));
    }

    fn solid(w: u32, h: u32, rgb: [u8; 3]) -> Thumb {
        Thumb::Ready {
            width: w,
            height: h,
            rgba: (0..w * h)
                .flat_map(|_| [rgb[0], rgb[1], rgb[2], 255])
                .collect(),
            unconverted: false,
        }
    }

    fn key(n: u8) -> [u8; 32] {
        [n; 32]
    }

    fn entry_count(cache: &Path) -> usize {
        fs::read_dir(cache.join("thumbs2")).unwrap().count()
    }

    #[test]
    fn repeated_saves_keep_one_file_per_scan() {
        let cache = tempfile::tempdir().unwrap();
        let scan = Path::new("/scans/a.tif");
        let file = entry_file(cache.path(), scan);
        for n in 0..20 {
            store(&file, &key(n), &solid(8, 8, [n, 0, 0])).unwrap();
        }
        assert_eq!(entry_count(cache.path()), 1);
        assert!(lookup(&file, &key(19)).is_some());
        assert!(lookup(&file, &key(0)).is_none());
        // Another scan gets its own file.
        store(
            &entry_file(cache.path(), Path::new("/scans/b.tif")),
            &key(1),
            &solid(8, 8, [0; 3]),
        )
        .unwrap();
        assert_eq!(entry_count(cache.path()), 2);
    }

    #[test]
    fn a_changed_scan_or_edits_file_makes_a_new_look() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let path = rgb_scan(dir.path(), "a.tif", 300, 200);
        let first = make_thumb(&path, cache.path());
        assert!(matches!(first, Thumb::Ready { .. }));
        let file = entry_file(cache.path(), &path);
        let stat = fs::metadata(&path).unwrap();
        let old = thumb_validity(&path, stat.len(), stat.modified().unwrap(), None);
        assert!(lookup(&file, &old).is_some());

        // An edits file appears: the old entry no longer matches.
        let sidecar = sidecar_path(&path);
        fs::write(&sidecar, b"{}").unwrap();
        let sidecar_time = fs::metadata(&sidecar).unwrap().modified().unwrap();
        let with_edits = thumb_validity(
            &path,
            stat.len(),
            stat.modified().unwrap(),
            Some(sidecar_time),
        );
        assert!(lookup(&file, &with_edits).is_none());
        // The new look is made, stored in the same file, and found.
        make_thumb(&path, cache.path());
        assert_eq!(entry_count(cache.path()), 1);
        assert!(lookup(&file, &with_edits).is_some());
        assert!(lookup(&file, &old).is_none());

        // The scan changes: same again.
        let later = stat.modified().unwrap() + Duration::from_secs(5);
        let changed = thumb_validity(&path, stat.len(), later, Some(sidecar_time));
        assert!(lookup(&file, &changed).is_none());
    }

    #[test]
    fn a_stale_or_torn_entry_is_a_miss() {
        let cache = tempfile::tempdir().unwrap();
        let file = entry_file(cache.path(), Path::new("/scans/a.tif"));
        let k = key(7);
        let look = solid(16, 16, [10, 120, 200]);
        store(&file, &k, &look).unwrap();
        let whole = fs::read(&file).unwrap();
        assert!(lookup(&file, &k).is_some());

        let damaged: Vec<Vec<u8>> = vec![
            // Torn: cut short in the body, in the header, inside the magic.
            whole[..whole.len() - 5].to_vec(),
            whole[..HEADER_LEN - 3].to_vec(),
            whole[..3].to_vec(),
            // A flipped byte in the body.
            {
                let mut b = whole.clone();
                let last = b.len() - 10;
                b[last] ^= 0xFF;
                b
            },
            // Another version.
            {
                let mut b = whole.clone();
                b[8] ^= 1;
                b
            },
        ];
        for bytes in damaged {
            fs::write(&file, &bytes).unwrap();
            assert!(lookup(&file, &k).is_none());
            // The store rewrites it, whole and valid.
            store(&file, &k, &look).unwrap();
            assert_eq!(fs::read(&file).unwrap(), whole);
            assert!(lookup(&file, &k).is_some());
        }
        // A bigger leftover is cut down when the entry is rewritten.
        let mut longer = whole.clone();
        longer.extend_from_slice(&[0u8; 50]);
        fs::write(&file, &longer).unwrap();
        assert!(lookup(&file, &k).is_none());
        store(&file, &k, &look).unwrap();
        assert_eq!(fs::read(&file).unwrap(), whole);
    }

    #[test]
    fn a_foreign_file_is_never_written() {
        let cache = tempfile::tempdir().unwrap();
        let file = entry_file(cache.path(), Path::new("/scans/a.tif"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"somebody else's notes").unwrap();
        assert!(store(&file, &key(1), &solid(8, 8, [0; 3])).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"somebody else's notes");
        assert!(lookup(&file, &key(1)).is_none());
    }

    #[test]
    fn a_zero_filled_entry_is_rewritten() {
        let cache = tempfile::tempdir().unwrap();
        let file = entry_file(cache.path(), Path::new("/scans/a.tif"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, [0u8; 100]).unwrap();
        store(&file, &key(1), &solid(8, 8, [5; 3])).unwrap();
        assert!(lookup(&file, &key(1)).is_some());

        // Zeros and then something else is not ours.
        let mut other = vec![0u8; 3];
        other.extend_from_slice(b"notes");
        fs::write(&file, &other).unwrap();
        assert!(store(&file, &key(1), &solid(8, 8, [5; 3])).is_err());
        assert_eq!(fs::read(&file).unwrap(), other);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_is_never_written() {
        let cache = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("precious");
        fs::write(&target, b"precious").unwrap();
        let file = entry_file(cache.path(), Path::new("/scans/a.tif"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        assert!(store(&file, &key(1), &solid(8, 8, [0; 3])).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"precious");
        assert!(lookup(&file, &key(1)).is_none());

        // A link to a file that is one of ours is not followed either.
        let ours = outside.path().join("ours");
        store(&ours, &key(2), &solid(8, 8, [0; 3])).unwrap();
        let before = fs::read(&ours).unwrap();
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&ours, &file).unwrap();
        assert!(store(&file, &key(3), &solid(8, 8, [9; 3])).is_err());
        assert_eq!(fs::read(&ours).unwrap(), before);
        assert!(lookup(&file, &key(2)).is_none());

        // A link at the name where nothing exists (nothing at its end).
        let nothing = outside.path().join("nothing");
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&nothing, &file).unwrap();
        assert!(store(&file, &key(1), &solid(8, 8, [0; 3])).is_err());
        assert!(!nothing.exists());
    }

    #[test]
    fn the_old_thumbs_folder_is_never_touched() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let old = cache.path().join("thumbs");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("0123.jpg"), b"old thumbnail").unwrap();
        let path = rgb_scan(dir.path(), "a.tif", 300, 200);
        make_thumb(&path, cache.path());
        make_thumb(&path, cache.path());
        fs::write(sidecar_path(&path), b"{}").unwrap();
        make_thumb(&path, cache.path());
        assert_eq!(fs::read(old.join("0123.jpg")).unwrap(), b"old thumbnail");
        assert_eq!(fs::read_dir(&old).unwrap().count(), 1);
        assert_eq!(entry_count(cache.path()), 1);
    }
}
