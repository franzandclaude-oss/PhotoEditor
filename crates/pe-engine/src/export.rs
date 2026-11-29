//! Export (plan, Task 11): what to write, checked before any work starts,
//! and the profile to write it in.

use crate::error::name_of;
use crate::install::{Left, NotPlaced, Placed, move_no_replace, put_in_place};
use crate::source::{SourceStamp, stamp_at};
use crate::{Develop, EditDoc, EngineError, Progress, Renderer, Resizer, Scan, ScanMemory};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use pe_color::IccProfile;
use pe_color::{Ch, FromWorking, quantize_u8, quantize_u16};
use pe_io::limits::{MAX_PIXELS, MAX_SIDE};
use pe_io::{
    Channels, ExportMeta, JpegWriteOpts, SampleDepth, Samples, TiffWriteOpts, TiffWriter,
    write_jpeg,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// The longest a JPEG's side can be.
const JPEG_MAX_SIDE: u32 = 65_535;
const MAX_PRINT_MM: f32 = 5_000.0;
const MAX_PPI: f32 = 10_000.0;

fn bad(why: impl Into<String>) -> EngineError {
    EngineError::BadExportSize(why.into())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ExportFormat {
    Tiff { sixteen_bit: bool, lzw: bool },
    Jpeg { quality: u8 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ExportSize {
    Original,
    LongEdgePx(u32),
    Print { long_edge_mm: f32, ppi: f32 },
}

/// By value, so presets work on the other computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OutputProfile {
    Source,
    Srgb,
    AdobeRgb,
    ProPhoto,
    DisplayP3,
    GrayGamma22,
    Custom { name: String, icc_base64: String },
}

/// What to export. No personal details: presets store this.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportSpec {
    pub format: ExportFormat,
    pub size: ExportSize,
    pub profile: OutputProfile,
}

/// An export that has passed the one gate for sizes (R2-M3).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedExport {
    pub width: u32,
    pub height: u32,
    pub out_channels: u8,
    /// The one buffer a JPEG is encoded from; `None` for a TIFF, which
    /// streams.
    pub whole_image_bytes: Option<u64>,
}

/// The spec on its own, with no image: what preset loading uses.
pub fn validate_spec(spec: &ExportSpec) -> Result<(), EngineError> {
    match spec.size {
        ExportSize::Original => {}
        ExportSize::LongEdgePx(n) => {
            if !(1..=MAX_SIDE).contains(&n) {
                return Err(bad(format!(
                    "the long edge must be from 1 to {MAX_SIDE} pixels"
                )));
            }
        }
        ExportSize::Print { long_edge_mm, ppi } => {
            if !(long_edge_mm.is_finite() && long_edge_mm > 0.0 && long_edge_mm <= MAX_PRINT_MM) {
                return Err(bad(format!(
                    "the print's long edge must be more than 0 and at most {MAX_PRINT_MM} mm"
                )));
            }
            if !(ppi.is_finite() && ppi > 0.0 && ppi <= MAX_PPI) {
                return Err(bad(format!(
                    "pixels per inch must be more than 0 and at most {MAX_PPI}"
                )));
            }
        }
    }
    if let ExportFormat::Jpeg { quality } = spec.format
        && !(1..=100).contains(&quality)
    {
        return Err(bad("JPEG quality must be from 1 to 100"));
    }
    Ok(())
}

/// The output size for `size` from a `w` × `h` picture.
pub fn output_pixels(size: &ExportSize, w: u32, h: u32) -> Result<(u32, u32), EngineError> {
    if w == 0 || h == 0 {
        return Err(bad("the picture has no pixels"));
    }
    let long = match *size {
        ExportSize::Original => return Ok((w, h)),
        ExportSize::LongEdgePx(n) => f64::from(n),
        ExportSize::Print { long_edge_mm, ppi } => {
            (f64::from(long_edge_mm) / 25.4 * f64::from(ppi)).round()
        }
    };
    let (src_long, src_short) = (f64::from(w.max(h)), f64::from(w.min(h)));
    let short = (src_short * long / src_long).round();
    if !(long.is_finite() && short.is_finite()) || long < 1.0 || short < 1.0 {
        return Err(bad("a side would be less than one pixel"));
    }
    if long > f64::from(MAX_SIDE) {
        return Err(bad(format!("a side would be more than {MAX_SIDE} pixels")));
    }
    let (long, short) = (long as u32, short as u32);
    Ok(if w >= h { (long, short) } else { (short, long) })
}

/// Whether `profile` is a grey one. A custom profile that can't be read is
/// an error.
fn is_gray(profile: &OutputProfile) -> Result<bool, EngineError> {
    Ok(match profile {
        OutputProfile::GrayGamma22 => true,
        OutputProfile::Custom { icc_base64, .. } => custom(icc_base64)?.is_gray(),
        _ => false,
    })
}

fn custom(icc_base64: &str) -> Result<IccProfile, EngineError> {
    let bytes = STANDARD
        .decode(icc_base64.as_bytes())
        .map_err(|_| pe_color::ColorError::BadProfile)?;
    Ok(IccProfile::from_bytes(&bytes)?)
}

/// The sizes and channels of an export from the numbers alone, with
/// "Source" taken as grey for one channel. **Use [`check_export`]**: it
/// gives the channels after tone and what "Source" really is for the
/// photo (a black-and-white colour photo's is a colour profile). Kept for
/// tests of the size rules.
#[doc(hidden)]
pub fn resolve_export(
    spec: &ExportSpec,
    src_w: u32,
    src_h: u32,
    src_channels: u8,
) -> Result<ResolvedExport, EngineError> {
    resolve_export_with(spec, src_w, src_h, src_channels, src_channels == 1)
}

/// Whether "Source" is a greyscale profile for `doc` applied to `scan`: the
/// one rule for "Source". It is the scan's own profile, so of the scan's
/// kind, except for a toned grey scan, which is written in Adobe RGB (call
/// C3). A colour photo made black-and-white keeps its scan's colour
/// profile (Ste's choice, decision 42).
fn source_is_gray(scan: &Scan, doc: &EditDoc) -> bool {
    scan.level0.channels == 1 && doc.tone.output_channels(1) == 1
}

/// Everything about an export that can be known before it starts, or why
/// it can't be done. `src_w` × `src_h` is the picture as it will be
/// exported (turned), `src_channels` 1 or 3 (after tone), and
/// `source_gray` whether "Source" is a greyscale profile.
fn resolve_export_with(
    spec: &ExportSpec,
    src_w: u32,
    src_h: u32,
    src_channels: u8,
    source_gray: bool,
) -> Result<ResolvedExport, EngineError> {
    validate_spec(spec)?;
    let (width, height) = output_pixels(&spec.size, src_w, src_h)?;
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(bad(format!(
            "that is {} million pixels; the most is {}",
            pixels / 1_000_000,
            MAX_PIXELS / 1_000_000
        )));
    }
    let out_channels = match spec.format {
        ExportFormat::Jpeg { .. } => {
            if width > JPEG_MAX_SIDE || height > JPEG_MAX_SIDE {
                return Err(bad(format!(
                    "a JPEG can be at most {JPEG_MAX_SIDE} pixels on a side"
                )));
            }
            3
        }
        ExportFormat::Tiff { .. } => {
            let gray_profile = match spec.profile {
                OutputProfile::Source => source_gray,
                ref other => is_gray(other)?,
            };
            match (src_channels, gray_profile) {
                (1, true) => 1,
                // A grey scan in a colour profile: neutral colour.
                (1, false) => 3,
                (_, true) => {
                    return Err(bad(
                        "a colour scan can't be written in a greyscale profile yet",
                    ));
                }
                (_, false) => 3,
            }
        }
    };
    let whole_image_bytes =
        matches!(spec.format, ExportFormat::Jpeg { .. }).then(|| pixels * u64::from(out_channels));
    Ok(ResolvedExport {
        width,
        height,
        out_channels,
        whole_image_bytes,
    })
}

/// Everything about exporting `doc` applied to `scan` that can be known
/// before it starts (sizes, channels, the JPEG's buffer), or why it can't
/// be done: the picture as it will be exported, turned, with its channels
/// after tone ([`Tone::output_channels`](crate::Tone::output_channels)).
/// Export, the app's check before queueing and the export window all use
/// this.
///
/// "Source" is counted as the kind of profile it will be for this photo
/// (`source_is_gray`): a black-and-white colour photo under Source is one
/// channel written in a colour profile, as R = G = B in a standard RGB
/// profile (call C3; Ste's choice on decision 42).
///
/// Where the size and channel rules refuse and [`resolve_output_profile`]
/// refuses too, the profile's reason is given: those rules know only the
/// channel count, and so can't tell a toned photo in a greyscale profile
/// (call C15) from a colour one with black-and-white off.
pub fn check_export(
    spec: &ExportSpec,
    scan: &Scan,
    doc: &EditDoc,
) -> Result<ResolvedExport, EngineError> {
    let level = &*scan.level0;
    let (w, h) = doc
        .geometry
        .placed((level.width, level.height), 0, (level.width, level.height))
        .output_size();
    let channels = doc.tone.output_channels(level.channels);
    let source_gray = source_is_gray(scan, doc);
    resolve_export_with(spec, w, h, channels, source_gray).map_err(|err| {
        match resolve_output_profile(spec, scan, doc) {
            Err(why) => why,
            Ok(_) => err,
        }
    })
}

/// The profile the exported file is written in, for `doc` applied to
/// `scan`.
///
/// "Source" is the scan's own profile (Adobe RGB for a colour scan without
/// one, Gray Gamma 2.2 for a grey one), except for a toned grey scan,
/// which is written in Adobe RGB (call C3). A colour photo made
/// black-and-white keeps its scan's colour profile: in a standard RGB
/// profile its pixels are R = G = B. It is written in Gray Gamma 2.2 only
/// when that is chosen.
///
/// A photo of three channels after tone can't be written in a greyscale
/// profile: a toned one says so (call C15), and a colour one with
/// black-and-white off gives stage 1's sentence.
pub fn resolve_output_profile(
    spec: &ExportSpec,
    scan: &Scan,
    doc: &EditDoc,
) -> Result<IccProfile, EngineError> {
    let scan_gray = scan.level0.channels == 1;
    let gray_after = doc.tone.output_channels(scan.level0.channels) == 1;
    if let ExportFormat::Jpeg { .. } = spec.format {
        return Ok(IccProfile::srgb());
    }
    let profile = match &spec.profile {
        OutputProfile::Source => match &scan.meta.icc {
            // A toned grey scan (call C3).
            _ if scan_gray && !source_is_gray(scan, doc) => IccProfile::adobe_rgb(),
            // A raw negative has no profile of its own (stage 3): whatever
            // is embedded is not read, so it cannot fail the export.
            Some(bytes) if !doc.is_raw_negative() => IccProfile::from_bytes(bytes)?,
            _ if scan_gray => IccProfile::gray_gamma22(),
            _ => IccProfile::adobe_rgb(),
        },
        OutputProfile::Srgb => IccProfile::srgb(),
        OutputProfile::AdobeRgb => IccProfile::adobe_rgb(),
        OutputProfile::ProPhoto => IccProfile::prophoto(),
        OutputProfile::DisplayP3 => IccProfile::display_p3(),
        OutputProfile::GrayGamma22 => IccProfile::gray_gamma22(),
        OutputProfile::Custom { icc_base64, .. } => custom(icc_base64)?,
    };
    if !gray_after && profile.is_gray() {
        // Stage 1's sentence only for a colour photo with black-and-white
        // off; three channels otherwise means toned.
        return Err(if !scan_gray && !doc.tone.bw.on {
            bad("a colour scan can't be written in a greyscale profile yet")
        } else {
            EngineError::TonedNeedsColour
        });
    }
    Ok(profile)
}

// ------------------------------------------------------------- exporting

/// Test hooks around the last identity check, before the rename.
#[doc(hidden)]
#[derive(Default)]
pub struct ExportHooks<'a> {
    pub before_second_check: Option<&'a dyn Fn()>,
    pub after_second_check: Option<&'a dyn Fn()>,
    /// For Replace: after the old file is set aside, before the export is
    /// put in its place.
    pub before_install: Option<&'a dyn Fn()>,
    /// Put the export in place by copying, as on a disk that can't move
    /// without replacing, from a source whose reads fail after the new
    /// file is made (S2-F2, R-C7). Unix only: elsewhere the copy fails
    /// before making its file.
    #[doc(hidden)]
    pub force_copy_failing_read: bool,
}

/// What is at an export's name now, by the export's own rules (S2-F1).
#[derive(Clone, Debug, PartialEq)]
pub enum DestinationNow {
    Absent,
    /// A file whose identity and modified time are known.
    Present(SourceStamp),
    /// Something there that can't be replaced safely: a folder, a broken
    /// link, a file whose identity or time the system won't give, or the
    /// scan itself. Why, as a sentence for the user.
    Unusable(String),
}

/// What the user agreed to when choosing the export's name (S2-F1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination {
    /// Nothing was there: nothing may be replaced.
    Absent,
    /// This file was there, and the user agreed to replace it.
    Confirmed(SourceStamp),
}

/// What is at `dest` now, by the export's own rules (`symlink_metadata`,
/// stamp, the scan's identity). Reads the disk: for the worker (R-C6).
pub fn destination_now(dest: &Path, scan: &Scan) -> DestinationNow {
    use std::io::ErrorKind;
    let name = name_of(dest);
    let unusable = DestinationNow::Unusable;
    let link = match std::fs::symlink_metadata(dest) {
        Ok(link) => link,
        Err(err) if err.kind() == ErrorKind::NotFound => return DestinationNow::Absent,
        Err(err) => {
            return unusable(format!(
                "Couldn't look at {name}: {err}. Choose a different name or folder."
            ));
        }
    };
    // What a link leads to; for anything else, the thing itself.
    let target = match std::fs::metadata(dest) {
        Ok(target) => target,
        Err(_) if link.file_type().is_symlink() => {
            return unusable(format!(
                "{name} is a link to something that isn't there, so it can't be replaced. Choose a different name."
            ));
        }
        Err(err) => {
            return unusable(format!(
                "Couldn't look at {name}: {err}. Choose a different name or folder."
            ));
        }
    };
    if link.is_dir() || target.is_dir() {
        return unusable(format!(
            "There is a folder called {name} there. Choose a different name."
        ));
    }
    // A pipe, a device or the like, or a link to one (S2-I3). Only an
    // ordinary file is replaced; the identity read below would also refuse
    // one swapped in after this look, without waiting on it.
    if !target.is_file() {
        return unusable(EngineError::NotAnOrdinaryFile(dest.to_path_buf()).to_string());
    }
    match known_stamp_at(dest) {
        None => unusable(format!(
            "This computer won't say exactly which file {name} is, so it can't be replaced safely. Choose a different name."
        )),
        Some(there) if may_be_the_scan(dest, scan, &there) => {
            unusable(EngineError::WouldOverwriteScan.to_string())
        }
        Some(there) => DestinationNow::Present(there),
    }
}

/// Whether a free `.replaced` name is left for `dest` (S2-F3, R-C18).
/// Advisory: a name can be taken after this answer, so the export still
/// decides when it sets the old file aside.
pub fn can_keep_old(dest: &Path) -> bool {
    (1..=MAX_KEPT).any(|n| std::fs::symlink_metadata(replaced_name(dest, n)).is_err())
}

/// Rows rendered together, in parallel.
const BAND: u32 = 64;
/// Bands rendered at once.
const BANDS_AT_ONCE: usize = 4;

/// Writes `doc` applied to `scan` to `dest` as `spec` asks.
///
/// `renderer` is built on `scan.level0_only()`: an export holds level 0 and
/// nothing else (R2-B4). The pixels go only into a new temporary file of
/// its own beside `dest`, renamed over `dest` when complete; on any error
/// or cancel that file, and only that file, is deleted (B3). `dest` is
/// refused if it is the scan itself, checked by file identity before
/// anything is written and again just before the rename.
///
/// `expected` is what the user agreed to at `dest` (S2-F1). If what is
/// there when the export starts is not that (something there when nothing
/// was, or a file other than the one agreed to, or that file changed),
/// `ConfirmAgain` before anything is written. A file agreed to and since
/// gone leaves nothing to replace.
#[allow(clippy::too_many_arguments)]
pub fn export(
    renderer: &Renderer,
    scan: &Scan,
    doc: &EditDoc,
    spec: &ExportSpec,
    meta: Option<&ExportMeta>,
    dest: &Path,
    expected: Destination,
    mem: &Arc<ScanMemory>,
    p: &Progress,
) -> Result<(), EngineError> {
    export_hooked(
        renderer,
        scan,
        doc,
        spec,
        meta,
        dest,
        expected,
        mem,
        p,
        &ExportHooks::default(),
    )
}

/// [`export`], with test hooks.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn export_hooked(
    renderer: &Renderer,
    scan: &Scan,
    doc: &EditDoc,
    spec: &ExportSpec,
    meta: Option<&ExportMeta>,
    dest: &Path,
    expected: Destination,
    mem: &Arc<ScanMemory>,
    p: &Progress,
    hooks: &ExportHooks,
) -> Result<(), EngineError> {
    // Everything that can be known first is checked first: nothing is
    // created or touched before this.
    let level = &*scan.level0;
    let (src_w, src_h) = doc
        .geometry
        .placed((level.width, level.height), 0, (level.width, level.height))
        .output_size();
    let resolved = check_export(spec, scan, doc)?;
    let profile = resolve_output_profile(spec, scan, doc)?;
    let develop = renderer.develop(doc);
    // What is at `dest` now. It must be what the user agreed to when
    // choosing the name (S2-F1): an export may wait in a queue, and the
    // file there may have changed meanwhile. A file agreed to and since
    // gone leaves nothing to replace.
    let approved = refuse_the_scan(dest, scan)?;
    let as_agreed = match (expected, &approved) {
        (_, None) => true,
        (Destination::Absent, Some(_)) => false,
        (Destination::Confirmed(agreed), Some(there)) => there.is_same_file(&agreed),
    };
    if !as_agreed {
        return Err(EngineError::ConfirmAgain(dest.to_path_buf()));
    }
    // Windows: the scan is held open without delete sharing, so the system
    // itself refuses a rename over it while the export runs.
    let _held = hold_scan(&scan.path);

    // A JPEG's one buffer is granted before it is made (R2-M3).
    let _grant = match resolved.whole_image_bytes {
        Some(bytes) => Some(
            mem.reserve(bytes)
                .ok_or_else(|| EngineError::too_large(bytes))?,
        ),
        None => None,
    };

    let save_failed = || EngineError::SaveFailed(dest.to_path_buf());
    let (temp, file) = TempFile::create(dest).map_err(|_| save_failed())?;
    let ppi = match spec.size {
        ExportSize::Print { ppi, .. } => Some(ppi),
        _ => scan.meta.dpi,
    };

    let written = write_pixels(
        renderer,
        doc,
        spec,
        &resolved,
        &profile,
        meta,
        ppi,
        file,
        (src_w, src_h, level.channels),
        &develop,
        p,
    );
    match written {
        Ok(()) => {}
        Err(EngineError::Cancelled) => return Err(EngineError::Cancelled),
        Err(err @ (EngineError::TooLarge { .. } | EngineError::Color(_))) => return Err(err),
        Err(_) => return Err(save_failed()),
    }

    if let Some(hook) = hooks.before_second_check {
        hook();
    }
    refuse_the_scan(dest, scan)?;
    if let Some(hook) = hooks.after_second_check {
        hook();
    }
    temp.commit(dest, approved.as_ref(), hooks)
}

/// `WouldOverwriteScan` if `dest` is the scan's own file, by identity: the
/// same file reached by another spelling, link or drive mapping counts.
///
/// Both the file that was opened, wherever it is now (R6-B1: renamed or
/// moved since), and whatever now has the scan's name are refused. Where
/// the identity or modified time of the file opened, or of the one at
/// `dest`, is not known, an existing `dest` is refused: it could be the
/// scan, and what replaces it could not be checked.
///
/// Otherwise what is at `dest` now, if anything.
fn refuse_the_scan(dest: &Path, scan: &Scan) -> Result<Option<SourceStamp>, EngineError> {
    // Nothing there (not even a link): it can't be the scan.
    if std::fs::symlink_metadata(dest).is_err() {
        return Ok(None);
    }
    // Something that isn't an ordinary file, or a link to one, put there
    // since the name was chosen (S2-I3): said as such. One swapped in
    // after this look is still refused below, without waiting on it.
    if std::fs::metadata(dest).is_ok_and(|there| !there.is_file()) {
        return Err(EngineError::NotAnOrdinaryFile(dest.to_path_buf()));
    }
    match known_stamp_at(dest) {
        Some(there) if !may_be_the_scan(dest, scan, &there) => Ok(Some(there)),
        _ => Err(EngineError::WouldOverwriteScan),
    }
}

/// The file at `dest` now, if the system gives both its identity and its
/// modified time.
fn known_stamp_at(dest: &Path) -> Option<SourceStamp> {
    stamp_at(dest).filter(|s| s.modified_ms.is_some() && s.file_id.is_some())
}

/// Whether `there`, the file at `dest`, is or may be the scan: the file
/// opened, wherever it is now, or whatever has its name. Without the
/// opened file's identity, any file may be.
fn may_be_the_scan(dest: &Path, scan: &Scan, there: &SourceStamp) -> bool {
    let may_be_opened = match (scan.source.file_id, there.file_id) {
        (Some(opened), Some(there)) => opened == there,
        _ => true,
    };
    may_be_opened || same_file::is_same_file(dest, &scan.path).unwrap_or(false)
}

/// How many names a replaced file can be kept under: `.replaced` and
/// `.replaced.2` to `.replaced.1000` (S2-F3).
const MAX_KEPT: u32 = 1000;

/// The `n`th name for a file set aside: `<dest>.replaced`, `.replaced.2`, …
fn replaced_name(dest: &Path, n: u32) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    match n {
        1 => name.push(".replaced"),
        n => name.push(format!(".replaced.{n}")),
    }
    PathBuf::from(name)
}

/// Why the file at `dest` could not be set aside.
enum NotSetAside {
    /// Every `.replaced` name is taken (S2-F3).
    NoNameLeft,
    /// `Unsupported` on a disk that can't move without replacing.
    Io(std::io::Error),
}

/// Moves what is at `dest` to the first free `.replaced` name, never
/// replacing anything: where it is now and, if the system says, what it
/// is. `None` if nothing is at `dest` now. A name taken is never
/// overwritten, however late it was taken.
fn set_aside(dest: &Path) -> Result<Option<(PathBuf, Option<SourceStamp>)>, NotSetAside> {
    use std::io::ErrorKind;
    for n in 1..=MAX_KEPT {
        let aside = replaced_name(dest, n);
        match move_no_replace(dest, &aside) {
            Ok(moved) => return Ok(Some((aside, moved))),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(NotSetAside::Io(err)),
        }
    }
    Err(NotSetAside::NoNameLeft)
}

#[cfg(windows)]
fn hold_scan(scan: &Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ only: no write and no delete (rename) sharing.
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x0000_0001)
        .open(scan)
        .ok()
}

#[cfg(not(windows))]
fn hold_scan(_scan: &Path) -> Option<std::fs::File> {
    None
}

/// The export's own temporary file: `.<dest name>.<16 hex digits>.part`
/// beside `dest`, new by construction, deleted on drop unless committed.
struct TempFile {
    path: PathBuf,
    committed: bool,
}

impl TempFile {
    fn create(dest: &Path) -> std::io::Result<(Self, std::fs::File)> {
        let folder = match dest.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let name = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        for attempt in 0u64..32 {
            let path = folder.join(format!(".{name}.{:016x}.part", random(attempt)));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => {
                    return Ok((
                        TempFile {
                            path,
                            committed: false,
                        },
                        file,
                    ));
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
        Err(std::io::Error::other("no free temporary name"))
    }

    /// Puts the export at `dest` without ever replacing a file it was not
    /// agreed to replace (R6-B1). `approved` is what was at `dest` when the
    /// export began, if anything: it is moved aside to a `.replaced` name
    /// and checked first, and kept there. Anything else found at `dest` is
    /// left there (`DestinationChanged`). Nothing is deleted but this
    /// export's own temporary file.
    fn commit(
        mut self,
        dest: &Path,
        approved: Option<&SourceStamp>,
        hooks: &ExportHooks,
    ) -> Result<(), EngineError> {
        use std::io::ErrorKind;
        let failed = || EngineError::SaveFailed(dest.to_path_buf());
        let changed = |kept_at| EngineError::DestinationChanged {
            dest: dest.to_path_buf(),
            kept_at,
        };
        let aside = match approved {
            None => None,
            Some(approved) => match set_aside(dest) {
                Ok(Some((aside, moved))) if moved.is_some_and(|m| m.is_same_file(approved)) => {
                    Some(aside)
                }
                // Not the file agreed to: it goes back.
                Ok(Some((other, _))) => {
                    let kept_at = move_no_replace(&other, dest).err().map(|_| other);
                    return Err(changed(kept_at));
                }
                // Gone: nothing to replace.
                Ok(None) => None,
                // Before anything has changed.
                Err(NotSetAside::NoNameLeft) => {
                    return Err(EngineError::TooManyKept(dest.to_path_buf()));
                }
                Err(NotSetAside::Io(err)) if err.kind() == ErrorKind::Unsupported => {
                    return Err(EngineError::CantReplaceHere(dest.to_path_buf()));
                }
                Err(NotSetAside::Io(_)) => return Err(failed()),
            },
        };
        if let Some(hook) = hooks.before_install {
            hook();
        }
        match put_in_place(&self.path, dest, hooks.force_copy_failing_read) {
            Ok(placed) => {
                // A copy leaves this export's own temporary file, removed
                // on drop; a move leaves nothing to remove.
                self.committed = placed == Placed::Moved;
                Ok(())
            }
            // A copy that made its file and then failed (S2-F2). The file
            // is left, emptied through its handle if it could be; a copy
            // only runs where nothing could be set aside, so nothing was.
            Err(NotPlaced {
                left: left @ (Left::Emptied | Left::Incomplete),
                ..
            }) => {
                // A copy runs only where a move can't, and then setting
                // aside refused first (`CantReplaceHere`).
                debug_assert!(aside.is_none(), "a copy ran after setting aside");
                Err(EngineError::LeftIncomplete {
                    dest: dest.to_path_buf(),
                    emptied: left == Left::Emptied,
                })
            }
            Err(NotPlaced { err, .. }) => {
                // What was set aside goes back if its name is free again.
                let kept_at = aside.filter(|aside| move_no_replace(aside, dest).is_err());
                if err.kind() == ErrorKind::AlreadyExists || kept_at.is_some() {
                    Err(changed(kept_at))
                } else {
                    Err(failed())
                }
            }
        }
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// 64 bits that differ from call to call: the time, the process and a
/// count, mixed.
fn random(attempt: u64) -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    h.write_u128(now);
    h.write_u32(std::process::id());
    h.write_u64(attempt);
    h.finish()
}

/// Renders, tones, resizes, converts and writes every row into `file`,
/// then flushes and syncs it. `develop` is the document's conversion and
/// tone: the rows the renderer gives are cached values, and it finishes
/// them.
#[allow(clippy::too_many_arguments)]
fn write_pixels(
    renderer: &Renderer,
    doc: &EditDoc,
    spec: &ExportSpec,
    resolved: &ResolvedExport,
    profile: &IccProfile,
    meta: Option<&ExportMeta>,
    ppi: Option<f32>,
    file: std::fs::File,
    (src_w, src_h, scan_ch): (u32, u32, u8),
    develop: &Develop,
    p: &Progress,
) -> Result<(), EngineError> {
    let out_ch = resolved.out_channels;
    let (out_w, out_h) = (resolved.width, resolved.height);
    // Channels after the develop: what is resized and converted.
    let src_ch = develop.out_channels();
    let ch = |n: u8| if n == 1 { Ch::Gray } else { Ch::Rgb };
    let to_out = FromWorking::new(profile, ch(src_ch), ch(out_ch))?;
    let mut resizer = Resizer::new(src_w, src_h, out_w, out_h, src_ch)?;
    let mut sink = Sink::new(spec, resolved, profile, meta, ppi, &file)?;

    let working_len = src_w as usize * usize::from(scan_ch);
    let row_len = src_w as usize * usize::from(src_ch);
    // Resized rows wait here until there are enough to convert in parallel.
    let rows = Rows {
        resized: out_w as usize * usize::from(src_ch),
        converted: out_w as usize * usize::from(out_ch),
    };
    let mut waiting = buffer(rows.resized * CONVERT_ROWS)?;
    let mut converted = buffer(rows.converted * CONVERT_ROWS)?;
    // The first failure while taking rows; the rest are skipped.
    let failed: std::cell::RefCell<Option<EngineError>> = std::cell::RefCell::new(None);
    let mut take = |done: &[f32]| {
        if failed.borrow().is_some() {
            return;
        }
        waiting.extend_from_slice(done);
        if waiting.len() >= rows.resized * CONVERT_ROWS
            && let Err(err) =
                convert_and_send(&to_out, rows, &mut waiting, &mut converted, &mut sink)
        {
            *failed.borrow_mut() = Some(err);
        }
    };
    let mut y0 = 0u32;
    while y0 < src_h {
        if p.cancel.load(Ordering::SeqCst) {
            return Err(EngineError::Cancelled);
        }
        // A few bands at once, rendered in parallel, used in order.
        let starts: Vec<u32> = (0..BANDS_AT_ONCE as u32)
            .map(|i| y0 + i * BAND)
            .filter(|y| *y < src_h)
            .collect();
        let bands: Vec<Result<Vec<f32>, EngineError>> = starts
            .par_iter()
            .map(|&y| {
                let rows = BAND.min(src_h - y);
                let mut band = buffer(rows as usize * working_len)?;
                band.resize(rows as usize * working_len, 0.0);
                renderer.working_rows(doc, y, rows, &mut band)?;
                // Conversion and tone, in design order before the resize,
                // in parallel (A10).
                if develop.is_identity() {
                    return Ok(band);
                }
                let mut toned = buffer(rows as usize * row_len)?;
                toned.resize(rows as usize * row_len, 0.0);
                develop.apply(&band, &mut toned);
                Ok(toned)
            })
            .collect();
        for band in bands {
            for row in band?.chunks_exact(row_len) {
                resizer.push_row(row, &mut take);
            }
        }
        if let Some(err) = failed.borrow_mut().take() {
            return Err(err);
        }
        y0 = y0.saturating_add(BAND * BANDS_AT_ONCE as u32);
        (p.report)(y0.min(src_h) as f32 / src_h as f32);
    }
    resizer.finish(&mut take);
    drop(take);
    if let Some(err) = failed.into_inner() {
        return Err(err);
    }
    convert_and_send(&to_out, rows, &mut waiting, &mut converted, &mut sink)?;
    if p.cancel.load(Ordering::SeqCst) {
        return Err(EngineError::Cancelled);
    }
    sink.finish(file)
}

/// Resized rows converted to the output profile together, in parallel.
const CONVERT_ROWS: usize = 64;

/// Values in one row, before and after the output conversion (they differ
/// when a grey scan is written in colour).
#[derive(Clone, Copy)]
struct Rows {
    resized: usize,
    converted: usize,
}

/// An empty buffer with room for `len` values, or `TooLarge`.
fn buffer(len: usize) -> Result<Vec<f32>, EngineError> {
    let mut v = Vec::new();
    v.try_reserve_exact(len)
        .map_err(|_| EngineError::too_large(len as u64 * 4))?;
    Ok(v)
}

/// Converts the rows waiting to the output profile, a row per task, and
/// hands them to the sink in order. Each row is converted on its own, so
/// the result is the same however the rows are shared out.
fn convert_and_send(
    to_out: &FromWorking,
    rows: Rows,
    waiting: &mut Vec<f32>,
    converted: &mut Vec<f32>,
    sink: &mut Sink,
) -> Result<(), EngineError> {
    let count = waiting.len() / rows.resized;
    converted.clear();
    converted.resize(count * rows.converted, 0.0);
    waiting
        .par_chunks_exact(rows.resized)
        .zip(converted.par_chunks_exact_mut(rows.converted))
        .for_each(|(src, dst)| to_out.apply(src, dst));
    waiting.clear();
    for row in converted.chunks_exact(rows.converted) {
        sink.take_row(row)?;
    }
    Ok(())
}

/// Rows in one strip of the TIFF writer.
const STRIP_ROWS: usize = 64;
/// Strips handed to the TIFF writer at a time, which it compresses in
/// parallel...
const STRIPS_AT_ONCE: usize = 8;
/// ...unless the rows waiting would take more than this.
const WRITE_BYTES: usize = 32 << 20;

/// Rows handed to the TIFF writer at a time: whole strips, as many as fit
/// [`WRITE_BYTES`] up to [`STRIPS_AT_ONCE`], and at least one.
fn write_rows(row_values: usize) -> usize {
    let row_bytes = row_values.max(1) * size_of::<f32>();
    let strips = (WRITE_BYTES / (row_bytes * STRIP_ROWS)).clamp(1, STRIPS_AT_ONCE);
    strips * STRIP_ROWS
}

/// Where converted rows (encoded values, 0 to 1) go, in order.
struct Sink {
    /// Values per output pixel: 1 or 3.
    channels: usize,
    width: usize,
    /// The next row's number, for the 8-bit dither.
    y: u32,
    kind: SinkKind,
}

enum SinkKind {
    Tiff {
        writer: TiffWriter,
        sixteen_bit: bool,
        /// Rows not yet handed to the writer, and the first one's number.
        rows: Vec<f32>,
        first: u32,
        /// Rows held before they are handed over.
        batch: usize,
    },
    Jpeg {
        rgb: Vec<u8>,
        opts: JpegWriteOpts,
    },
}

impl Sink {
    fn new(
        spec: &ExportSpec,
        resolved: &ResolvedExport,
        profile: &IccProfile,
        meta: Option<&ExportMeta>,
        ppi: Option<f32>,
        file: &std::fs::File,
    ) -> Result<Self, EngineError> {
        let (width, height) = (resolved.width, resolved.height);
        let channels = usize::from(resolved.out_channels);
        let kind = match spec.format {
            ExportFormat::Tiff { sixteen_bit, lzw } => {
                let opts = TiffWriteOpts {
                    width,
                    height,
                    channels: if channels == 1 {
                        Channels::Gray
                    } else {
                        Channels::Rgb
                    },
                    depth: if sixteen_bit {
                        SampleDepth::U16
                    } else {
                        SampleDepth::U8
                    },
                    lzw,
                    icc: Some(profile.bytes().to_vec()),
                    ppi,
                    meta: meta.cloned(),
                };
                SinkKind::Tiff {
                    writer: TiffWriter::create(file.try_clone()?, opts)?,
                    sixteen_bit,
                    rows: Vec::new(),
                    first: 0,
                    batch: write_rows(width as usize * channels),
                }
            }
            ExportFormat::Jpeg { quality } => {
                let bytes = resolved.whole_image_bytes.unwrap_or(0);
                let mut rgb = Vec::new();
                rgb.try_reserve_exact(bytes as usize)
                    .map_err(|_| EngineError::too_large(bytes))?;
                SinkKind::Jpeg {
                    rgb,
                    opts: JpegWriteOpts {
                        width,
                        height,
                        quality,
                        icc: profile.bytes().to_vec(),
                        ppi,
                        meta: meta.cloned(),
                    },
                }
            }
        };
        Ok(Sink {
            channels,
            width: width as usize,
            y: 0,
            kind,
        })
    }

    fn take_row(&mut self, row: &[f32]) -> Result<(), EngineError> {
        let y = self.y;
        self.y += 1;
        match &mut self.kind {
            SinkKind::Tiff {
                writer,
                sixteen_bit,
                rows,
                first,
                batch,
            } => {
                rows.extend_from_slice(row);
                if rows.len() >= row.len() * *batch {
                    flush_rows(
                        writer,
                        *sixteen_bit,
                        rows,
                        self.channels,
                        self.width,
                        *first,
                    )?;
                    *first = y + 1;
                }
            }
            SinkKind::Jpeg { rgb, .. } => {
                let mut out = vec![0u8; row.len()];
                quantize_u8(row, &mut out, 0, y, self.channels as u32);
                rgb.extend_from_slice(&out);
            }
        }
        Ok(())
    }

    fn finish(self, file: std::fs::File) -> Result<(), EngineError> {
        match self.kind {
            SinkKind::Tiff {
                mut writer,
                sixteen_bit,
                mut rows,
                first,
                ..
            } => {
                if !rows.is_empty() {
                    flush_rows(
                        &mut writer,
                        sixteen_bit,
                        &mut rows,
                        self.channels,
                        self.width,
                        first,
                    )?;
                }
                writer.finish()?;
            }
            SinkKind::Jpeg { rgb, opts } => {
                let mut out = std::io::BufWriter::new(file.try_clone()?);
                write_jpeg(&mut out, opts, &rgb)?;
                out.flush()?;
            }
        }
        file.sync_all()?;
        Ok(())
    }
}

/// Quantises the rows waiting, a row per task, and hands them to the
/// writer. `first` is the first one's row number (for the 8-bit dither).
fn flush_rows(
    writer: &mut TiffWriter,
    sixteen_bit: bool,
    rows: &mut Vec<f32>,
    channels: usize,
    width: usize,
    first: u32,
) -> Result<(), EngineError> {
    let row_len = width * channels;
    let samples = if sixteen_bit {
        let mut out = vec![0u16; rows.len()];
        rows.par_chunks(row_len)
            .zip(out.par_chunks_mut(row_len))
            .for_each(|(src, dst)| quantize_u16(src, dst));
        Samples::U16(out)
    } else {
        let mut out = vec![0u8; rows.len()];
        rows.par_chunks(row_len)
            .zip(out.par_chunks_mut(row_len))
            .enumerate()
            .for_each(|(i, (src, dst))| {
                quantize_u8(src, dst, 0, first + i as u32, channels as u32);
            });
        Samples::U8(out)
    };
    writer.write_rows(&samples)?;
    rows.clear();
    Ok(())
}
