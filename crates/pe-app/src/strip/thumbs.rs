//! One scan's thumbnail (plan, Task 15): the edited look from its edits
//! file if it has one, else a quick look at the scan itself, kept in the
//! app's cache so the next time is instant.

use pe_color::IccProfile;
use pe_engine::{EditDoc, EngineError, classify, peek_meta, quick_preview, resolve_input_profile};
use pe_io::{Channels, IoError, JpegWriteOpts, write_jpeg};
use pe_sidecar::{load_preview, sidecar_path};
use std::fs;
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
    },
    /// Drawn as a grey tile with the file's name.
    Unreadable,
    /// Another large file is being read: try again later. Never cached
    /// (R3-M1).
    Busy,
}

/// The name a thumbnail is cached under: it changes whenever the scan or
/// its edits file does.
pub fn thumb_cache_key(
    path: &Path,
    len: u64,
    modified: SystemTime,
    sidecar_modified: Option<SystemTime>,
) -> String {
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
    hasher.finalize().to_hex()[..32].to_string()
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
    let cached = cache_file(
        cache_dir,
        &thumb_cache_key(path, stat.len(), modified, sidecar_modified),
    );

    // Made before: the scan and its edits file are as they were then.
    if let Some(thumb) = fs::read(&cached)
        .ok()
        .and_then(|bytes| decode_checked(&bytes))
    {
        return thumb;
    }
    // The edited look, from the edits file.
    let from_edits = sidecar_modified
        .and_then(|_| load_preview(&sidecar))
        .and_then(|bytes| decode_checked(&bytes));
    let thumb = match from_edits {
        Some(thumb) => thumb,
        // The scan as it is.
        None => match from_scan(path) {
            Ok(thumb) => thumb,
            Err(EngineError::Io(IoError::Busy)) => return Thumb::Busy,
            Err(_) => return Thumb::Unreadable,
        },
    };
    let thumb = shrink(thumb);
    // A cache that can't be written only costs time next time.
    let _ = store(&cached, &thumb);
    thumb
}

fn cache_file(cache_dir: &Path, key: &str) -> PathBuf {
    cache_dir.join("thumbs").join(format!("{key}.jpg"))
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
    Ok(Thumb::Ready {
        width,
        height,
        rgba,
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
    })
}

/// No longer than [`THUMB_LONG_EDGE`] on its longer side: each pixel the
/// average of the ones it covers. A smaller picture is kept as it is.
fn shrink(thumb: Thumb) -> Thumb {
    let Thumb::Ready {
        width,
        height,
        rgba,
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
    }
}

/// Keeps `thumb` in the cache, written whole under another name first.
fn store(file: &Path, thumb: &Thumb) -> std::io::Result<()> {
    let Thumb::Ready {
        width,
        height,
        rgba,
    } = thumb
    else {
        return Ok(());
    };
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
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
    let temp = file.with_extension("jpg.tmp");
    fs::write(&temp, jpeg)?;
    fs::rename(&temp, file)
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
    fn cache_key_changes_with_sidecar_mtime() {
        let path = Path::new("/scans/a.tif");
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let later = t + Duration::from_secs(1);
        let key = thumb_cache_key(path, 10, t, None);
        assert!(!key.is_empty());
        assert_eq!(key, thumb_cache_key(path, 10, t, None));
        assert_ne!(key, thumb_cache_key(path, 10, t, Some(t)));
        assert_ne!(
            thumb_cache_key(path, 10, t, Some(t)),
            thumb_cache_key(path, 10, t, Some(later))
        );
        assert_ne!(key, thumb_cache_key(path, 11, t, None));
        assert_ne!(key, thumb_cache_key(path, 10, later, None));
        assert_ne!(key, thumb_cache_key(Path::new("/scans/b.tif"), 10, t, None));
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
}
