//! Sidecars on disk: where they live, reading them, and the save that never
//! loses the last good copy.
//!
//! The container is a zip holding `edit.json`, an empty `heals/` folder
//! (reserved for stage 4) and `preview.jpg` when there is one.

use crate::format::{
    FORMAT_VERSION, MAX_EDIT_JSON_BYTES, MAX_PREVIEW_BYTES, MAX_ZIP_ENTRIES, Sidecar,
    has_newer_recipe, matches, random_hex,
};
use crate::hidden::create_new_hidden;
use crate::{SidecarError, container, migrate};
use pe_engine::Fingerprint;
use serde::Deserialize;
use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread;
use std::time::Duration;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const EDIT_JSON: &str = "edit.json";
const PREVIEW_JPG: &str = "preview.jpg";
const HEALS_DIR: &str = "heals/";

/// How often a step is tried again when something else (OneDrive, a virus
/// scanner) is holding the file, and how long to wait in between.
const RETRIES: u32 = 5;
const RETRY_WAIT: Duration = Duration::from_millis(100);

/// Random hex digits in a temporary file's name.
const TEMP_HEX_DIGITS: usize = 16;

// ------------------------------------------------------------------ paths

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn backup_of(path: &Path) -> PathBuf {
    with_suffix(path, ".bak")
}

/// The `n`th name for a kept copy: `.replaced`, `.replaced.2`, …
fn replaced(path: &Path, n: u32) -> PathBuf {
    match n {
        1 => with_suffix(path, ".replaced"),
        n => with_suffix(path, &format!(".replaced.{n}")),
    }
}

/// Where a scan's sidecar lives: beside it, as `<scan filename>.pedit`.
pub fn sidecar_path(scan: &Path) -> PathBuf {
    with_suffix(scan, ".pedit")
}

/// Where a scan's sidecar lives when the scan's folder cannot be written.
/// Named from the scan's path **and** its fingerprint, so it belongs to one
/// file in one place.
pub fn fallback_path(data_dir: &Path, scan: &Path, fp: &Fingerprint) -> PathBuf {
    let mut hasher = blake3::Hasher::new();
    hasher.update(scan.as_os_str().as_encoded_bytes());
    hasher.update(&[0]);
    hasher.update(&fp.file_len.to_le_bytes());
    hasher.update(&fp.width.to_le_bytes());
    hasher.update(&fp.height.to_le_bytes());
    hasher.update(fp.sample_hash.as_bytes());
    let hex = hasher.finalize().to_hex();
    data_dir.join(format!("{}.pedit", &hex[..32]))
}

// --------------------------------------------------------- held-file retry

/// Whether `err` means that another program is holding the file just now.
/// Only Windows refuses access for that reason; elsewhere a refusal is a
/// matter of permissions and trying again changes nothing.
fn is_held(err: &io::Error) -> bool {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    cfg!(windows)
        && matches!(
            err.raw_os_error(),
            Some(ACCESS_DENIED | SHARING_VIOLATION | LOCK_VIOLATION)
        )
}

/// Runs `step`, and runs it again (up to `RETRIES` more times, `RETRY_WAIT`
/// apart) while it fails only because another program is holding a file.
/// Any other error comes back at once. Public so that other files of ours
/// that are written and renamed follow the same rule.
pub fn retrying<T>(mut step: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut tries = 0;
    loop {
        match step() {
            Err(err) if is_held(&err) && tries < RETRIES => {
                tries += 1;
                thread::sleep(RETRY_WAIT);
            }
            other => return other,
        }
    }
}

// ---------------------------------------------------------------- reading

/// A file that remembers the first real I/O failure met while reading it,
/// so that "the disk failed" is not mistaken for "the content is damaged".
struct Tracked {
    file: File,
    failure: Rc<RefCell<Option<io::Error>>>,
}

impl Tracked {
    fn note<T>(&self, result: io::Result<T>) -> io::Result<T> {
        result.map_err(|err| {
            let kind = err.kind();
            // A seek to an impossible place is the content's doing, not the
            // disk's; an interrupted call is simply made again.
            // (Windows has its own code for a seek to before the start.)
            const NEGATIVE_SEEK: i32 = 131;
            let bad_seek = kind == ErrorKind::InvalidInput
                || (cfg!(windows) && err.raw_os_error() == Some(NEGATIVE_SEEK));
            if !bad_seek && kind != ErrorKind::Interrupted {
                self.failure.borrow_mut().get_or_insert(err);
            }
            io::Error::from(kind)
        })
    }
}

impl Read for Tracked {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let result = self.file.read(buf);
        self.note(result)
    }
}

impl Seek for Tracked {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let result = self.file.seek(pos);
        self.note(result)
    }
}

/// One entry of the container, if it is there and holds at most `max`
/// bytes. It is read through a limit, so a header that lies about the size
/// cannot cause a large allocation.
fn read_entry<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    max: u64,
) -> Option<Vec<u8>> {
    let entry = archive.by_name(name).ok()?;
    if entry.size() > max {
        return None;
    }
    let mut bytes = Vec::new();
    entry.take(max + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}

/// The sidecar in an open container: `Corrupt` if anything about it is
/// invalid, `TooNew` if a later version of the program wrote it.
fn parse<R: Read + Seek>(mut reader: R) -> Result<Sidecar, SidecarError> {
    /// The one field read before anything else is trusted.
    #[derive(Deserialize)]
    struct Probe {
        format_version: u64,
    }

    if !container::check(&mut reader)? {
        return Err(SidecarError::Corrupt);
    }
    let mut archive = ZipArchive::new(reader).map_err(|_| SidecarError::Corrupt)?;
    // Already refused by the check; kept in case the two ever disagree.
    if archive.len() > MAX_ZIP_ENTRIES || archive.has_duplicate_names() {
        return Err(SidecarError::Corrupt);
    }
    let json =
        read_entry(&mut archive, EDIT_JSON, MAX_EDIT_JSON_BYTES).ok_or(SidecarError::Corrupt)?;
    let probe: Probe = serde_json::from_slice(&json).map_err(|_| SidecarError::Corrupt)?;
    if probe.format_version > u64::from(FORMAT_VERSION) {
        return Err(SidecarError::TooNew);
    }
    // Not greater than FORMAT_VERSION, so it fits.
    let from = probe.format_version as u32;
    // A conversion of a newer recipe is found before the full read, which
    // may not be able to parse what a newer version wrote.
    if from == FORMAT_VERSION && has_newer_recipe(&json) {
        return Err(SidecarError::TooNew);
    }
    let sidecar: Sidecar = if from == FORMAT_VERSION {
        // Read straight into its own shape: fields this version does not
        // know are skipped without being held in memory, so a small file
        // cannot be made to cost a great deal of it.
        serde_json::from_slice(&json).map_err(|_| SidecarError::Corrupt)?
    } else {
        migrate::read_older(&json, from).ok_or(SidecarError::Corrupt)?
    };
    // A conversion made by a newer version is `TooNew`, not damage.
    sidecar.validate().map_err(|err| match err {
        SidecarError::TooNew => SidecarError::TooNew,
        _ => SidecarError::Corrupt,
    })?;
    let mut sidecar = sidecar;
    sidecar.share_profiles();
    Ok(sidecar)
}

fn read_once(path: &Path) -> Result<Sidecar, SidecarError> {
    let file = File::open(path)?;
    let failure = Rc::new(RefCell::new(None));
    let parsed = parse(BufReader::new(Tracked {
        file,
        failure: Rc::clone(&failure),
    }));
    if let Some(err) = failure.borrow_mut().take() {
        return Err(SidecarError::Os(err));
    }
    parsed
}

/// Reads and validates the file at `path` and nothing else.
///
/// - `Os`: the file is not there (kind not-found) or could not be read. A
///   file that is being held by another program is tried again a few times
///   first.
/// - `TooNew`: a later version of the program wrote it.
/// - `Corrupt`: it was read, and its content is invalid.
fn read_one(path: &Path) -> Result<Sidecar, SidecarError> {
    let mut tries = 0;
    loop {
        match read_once(path) {
            Err(SidecarError::Os(err)) if is_held(&err) && tries < RETRIES => {
                tries += 1;
                thread::sleep(RETRY_WAIT);
            }
            other => return other,
        }
    }
}

fn is_not_found(err: &SidecarError) -> bool {
    matches!(err, SidecarError::Os(err) if err.kind() == ErrorKind::NotFound)
}

/// What [`load`] found.
#[derive(Debug, PartialEq)]
pub enum Loaded {
    Ok(Sidecar),
    /// The sidecar itself was damaged or missing; this is its backup, which
    /// holds the save before the last.
    RecoveredFromBackup(Sidecar),
}

/// Loads the sidecar at `path`, falling back to its backup only when that
/// is safe.
///
/// 1. The file cannot be read (held by another program, no permission, a
///    disk error): `Err(Os)`. **The backup is not tried:** a file that
///    exists but cannot be read may be newer than its backup, and must not
///    be taken for missing or damaged.
/// 2. A newer version of the program wrote it: `Err(TooNew)`. **The backup
///    is not tried:** a newer file is never bypassed for an older one.
/// 3. Its content is invalid, or it does not exist: the backup is read by
///    the same rules. Valid → `RecoveredFromBackup`; newer → `Err(TooNew)`;
///    anything else → `Err(Corrupt)`. If neither file exists the error is
///    `Os` of kind not-found, which means "this photo has no sidecar".
///
/// Leftover temporary files of a save that was cut short are never touched
/// here: the app deletes only the temporary file it made itself.
pub fn load(path: &Path) -> Result<Loaded, SidecarError> {
    let main = match read_one(path) {
        Ok(sidecar) => return Ok(Loaded::Ok(sidecar)),
        Err(SidecarError::Corrupt) => SidecarError::Corrupt,
        Err(err) if is_not_found(&err) => err,
        Err(err) => return Err(err),
    };
    match read_one(&backup_of(path)) {
        Ok(sidecar) => Ok(Loaded::RecoveredFromBackup(sidecar)),
        Err(SidecarError::TooNew) => Err(SidecarError::TooNew),
        Err(err) if is_not_found(&err) && is_not_found(&main) => Err(main),
        Err(_) => Err(SidecarError::Corrupt),
    }
}

/// Reads and validates the file at `path` **only**. Never falls back to the
/// backup. This is what [`save`] uses to decide whether the main file may
/// be copied into the backup.
pub fn load_main_only(path: &Path) -> Result<Sidecar, SidecarError> {
    read_one(path)
}

/// The preview stored in the sidecar at `path`, if there is one of at most
/// [`MAX_PREVIEW_BYTES`]. The bytes are whatever was stored: the caller
/// checks that they are a picture, and how large, before decoding them.
pub fn load_preview(path: &Path) -> Option<Vec<u8>> {
    let mut reader = BufReader::new(File::open(path).ok()?);
    if !container::check(&mut reader).ok()? {
        return None;
    }
    let mut archive = ZipArchive::new(reader).ok()?;
    if archive.len() > MAX_ZIP_ENTRIES || archive.has_duplicate_names() {
        return None;
    }
    read_entry(&mut archive, PREVIEW_JPG, MAX_PREVIEW_BYTES)
}

/// A `*.pedit` in `folder` whose scan (the name without `.pedit`) is no
/// longer there and whose stored fingerprint is `fp`: the edits of a scan
/// that has since been renamed.
pub fn find_orphan(folder: &Path, fp: &Fingerprint) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let scan = name.to_str()?.strip_suffix(".pedit")?;
            (!scan.is_empty() && !folder.join(scan).exists()).then(|| entry.path())
        })
        .collect();
    candidates.sort();
    candidates
        .into_iter()
        .find(|path| read_one(path).is_ok_and(|sidecar| matches(&sidecar, fp)))
}

// ----------------------------------------------------------------- copies

/// Length and blake3 of a file: what "the same content" means here.
fn digest(path: &Path) -> io::Result<(u64, blake3::Hash)> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let len = io::copy(&mut file, &mut hasher)?;
    Ok((len, hasher.finalize()))
}

fn holds(path: &Path, content: (u64, blake3::Hash)) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.len() == content.0)
        && digest(path).is_ok_and(|found| found == content)
}

/// Copies `from` to `to`, which must not exist, and makes sure the copy is
/// on the disk. A copy that fails part-way is emptied through its own
/// handle and left, not removed by name: a file put at that name in the
/// meantime would be deleted instead (S2-A1). The empty file keeps its name
/// taken, so the next kept copy goes under the next free name.
fn copy_new(from: &Path, to: &Path) -> io::Result<()> {
    copy_new_from(|| File::open(from), to, || {})
}

/// As [`copy_new`], with the source given as something that opens it. The
/// source is opened (and waited for) before the copy is made, so a source
/// that cannot be opened leaves nothing behind. `created` runs as soon as
/// the copy exists, before anything can fail, so the caller can register it.
fn copy_new_from<R: Read>(
    mut open: impl FnMut() -> io::Result<R>,
    to: &Path,
    created: impl FnOnce(),
) -> io::Result<()> {
    let mut first = Some(retrying(&mut open)?);
    // Another program holding the copy is waited for, as elsewhere; each
    // try starts the copy again in the same file.
    let mut copy = retrying(|| new_file(to))?;
    created();
    let written = retrying(|| {
        let mut source = match first.take() {
            Some(source) => source,
            None => open()?,
        };
        fill(&mut copy, &mut source)
    });
    if written.is_err() {
        let _ = copy.set_len(0);
    }
    written
}

/// A new file of the edits family, made hidden (see [`crate::hidden`]).
fn new_file(to: &Path) -> io::Result<File> {
    create_new_hidden(to)
}

/// Makes `copy` hold exactly what `source` gives, on the disk.
fn fill(copy: &mut File, source: &mut impl Read) -> io::Result<()> {
    copy.set_len(0)?;
    copy.seek(SeekFrom::Start(0))?;
    io::copy(source, copy)?;
    copy.sync_all()
}

/// The first `n` for which neither `.replaced[.n]` nor its `.bak` exists,
/// so that a kept file never sits beside an unrelated one of an earlier
/// time.
fn first_free(path: &Path, from: u32) -> io::Result<u32> {
    (from..=10_000)
        .find(|&n| {
            let name = replaced(path, n);
            !name.exists() && !backup_of(&name).exists()
        })
        .ok_or_else(|| io::Error::other("Too many kept copies of the edits file."))
}

/// Keeps a copy of the main file at `path` under a `.replaced` name and
/// returns that name. If a kept copy with the same content is already
/// there (from an earlier try of this save), it is used and nothing is
/// copied.
fn keep_main(path: &Path) -> io::Result<PathBuf> {
    let content = digest(path)?;
    let free = first_free(path, 1)?;
    if let Some(same) = (1..free)
        .map(|n| replaced(path, n))
        .find(|name| holds(name, content))
    {
        return Ok(same);
    }
    let name = replaced(path, free);
    copy_new(path, &name)?;
    Ok(name)
}

/// Keeps a copy of the backup of `path` beside the kept main file (or, if
/// none was kept in this save, under the next free `.replaced` name), with
/// `.bak` added. An identical kept copy that is already there is reused.
/// The backup itself is not touched.
fn keep_backup(path: &Path, kept_main: Option<&Path>) -> io::Result<()> {
    let backup = backup_of(path);
    let content = digest(&backup)?;
    let free = first_free(path, 1)?;
    let already = (1..free)
        .map(|n| backup_of(&replaced(path, n)))
        .any(|name| holds(&name, content));
    if already {
        return Ok(());
    }
    let name = match kept_main.map(backup_of) {
        Some(beside_main) if !beside_main.exists() => beside_main,
        _ => backup_of(&replaced(path, free)),
    };
    copy_new(&backup, &name)
}

/// Renames an existing sidecar to `<path>.replaced` (or `.replaced.2`,
/// `.replaced.3`, … if taken), and its `.bak`, if any, to the same name
/// plus `.bak`. Never deletes and never overwrites. Returns the new name of
/// the sidecar (of the backup, if there was only a backup), or `None` if
/// there was nothing to set aside.
///
/// For a sidecar that has been superseded elsewhere (the fallback copy,
/// once a save beside the scan has succeeded). It is **not** used on the
/// file a save is about to replace: [`save`] handles that itself and never
/// leaves the destination empty.
pub fn set_aside(path: &Path) -> io::Result<Option<PathBuf>> {
    let backup = backup_of(path);
    let (has_main, has_backup) = (path.try_exists()?, backup.try_exists()?);
    if !has_main && !has_backup {
        return Ok(None);
    }
    let name = replaced(path, first_free(path, 1)?);
    let backup_name = backup_of(&name);
    // The backup first: if the second rename fails, what is left is a
    // sidecar without a backup, not a backup that `load` would bring back.
    if has_backup {
        retrying(|| fs::rename(&backup, &backup_name))?;
    }
    if has_main {
        retrying(|| fs::rename(path, &name))?;
        Ok(Some(name))
    } else {
        Ok(Some(backup_name))
    }
}

// ----------------------------------------------------------------- saving

/// The steps of [`save`], in order, for fault-injection tests.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveStep {
    WriteTemp,
    KeepAside,
    CopyBackup,
    ReplaceBackup,
    ReplaceMain,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// The step fails. If the save would have skipped the step, it fails at
    /// the point where the step would have been.
    At(SaveStep),
    /// `KeepAside` fails at its very end, after the backup has been copied
    /// aside as well.
    AfterBackupKeptAside,
}

/// What is at the destination before a save.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    Nothing,
    /// A valid sidecar of the lineage being saved: the ordinary case.
    Same,
    /// Something that is not a continuation of what is being written: a
    /// valid sidecar of another lineage, or invalid content.
    NotOurs,
}

/// Files made by one save that must not outlive it if it fails.
#[derive(Default)]
struct Temps(Vec<PathBuf>);

impl Temps {
    fn done_with(&mut self, path: &Path) {
        self.0.retain(|temp| temp != path);
    }
}

impl Drop for Temps {
    fn drop(&mut self) {
        for temp in &self.0 {
            let _ = fs::remove_file(temp);
        }
    }
}

fn zip_failed(err: ZipError) -> io::Error {
    match err {
        ZipError::Io(err) => err,
        other => io::Error::other(other.to_string()),
    }
}

/// Writes the container to `file` and makes sure it is on the disk.
fn write_container(file: File, json: &[u8], preview: Option<&[u8]>) -> io::Result<()> {
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    // A JPEG does not get smaller.
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut zip = ZipWriter::new(BufWriter::new(file));
    zip.start_file(EDIT_JSON, deflated).map_err(zip_failed)?;
    zip.write_all(json)?;
    zip.add_directory(HEALS_DIR, stored).map_err(zip_failed)?;
    if let Some(preview) = preview {
        zip.start_file(PREVIEW_JPG, stored).map_err(zip_failed)?;
        zip.write_all(preview)?;
    }
    let file = zip
        .finish()
        .map_err(zip_failed)?
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?;
    file.sync_all()
}

fn made_to_fail(step: &str) -> SidecarError {
    SidecarError::Os(io::Error::other(format!(
        "The save was made to fail at {step}."
    )))
}

/// Makes sure the renames in `path`'s folder are on the disk. Needed on
/// macOS and Linux; Windows has no such thing. A failure changes nothing:
/// the save has happened.
fn sync_folder(path: &Path) {
    #[cfg(unix)]
    if let Some(folder) = path.parent() {
        let folder = match folder.as_os_str().is_empty() {
            true => Path::new("."),
            false => folder,
        };
        let _ = File::open(folder).and_then(|folder| folder.sync_all());
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Saves `sidecar` at `path`, with `preview_jpeg` inside it if given (a
/// preview larger than [`MAX_PREVIEW_BYTES`] is left out; the edits are
/// what matters).
///
/// **The rule:** at every instant, and after a failure at any step, at
/// least one of `<path>` and `<path>.bak` is a sidecar that loads and
/// validates, provided one was before the save began. The current file is
/// never moved out of the way, and a file that does not validate is never
/// copied into the backup.
///
/// 0. Nothing is written if `sidecar` is invalid, or if the file at `path`
///    or its backup was written by a newer version of the program
///    (`TooNew`) or exists but cannot be read (`Os`).
/// 1. `WriteTemp`: the new sidecar is written to a temporary file of this
///    save's own, beside the destination.
/// 2. `KeepAside`: a main file that is not a continuation of what is being
///    written (invalid content, or another lineage) is **copied** to
///    `<path>.replaced` (`.replaced.2`, … if taken). A backup that is valid
///    and of another lineage is **copied** to the same name plus `.bak`;
///    the backup itself stays where it is, because until step 5 it may be
///    the only copy that `load` can recover. Identical copies that are
///    already there are reused, so a save that is tried again does not
///    leave a row of them.
/// 3. `CopyBackup` and 4. `ReplaceBackup`: **only if the main file is a
///    valid sidecar of the same lineage**, it is copied to a temporary file
///    that is then renamed over `<path>.bak`. Otherwise the backup is left
///    exactly as it is: an abandoned or damaged main file never becomes the
///    backup of the new one.
/// 5. `ReplaceMain`: the temporary file of step 1 is renamed over `<path>`.
///
/// Both renames either replace the destination or leave it as it was. On
/// failure the temporary files made by this call, and no others, are
/// removed, and the error is returned. Steps that fail because another
/// program is holding a file are tried again up to five times, 100 ms
/// apart.
///
/// Only one save per path may run at a time; the caller sees to that.
pub fn save(
    path: &Path,
    sidecar: &Sidecar,
    preview_jpeg: Option<&[u8]>,
) -> Result<(), SidecarError> {
    save_with(path, sidecar, preview_jpeg, Fault::None)
}

/// Behaves as [`save`], but the named step fails.
#[doc(hidden)]
pub fn save_failing_at(
    path: &Path,
    sidecar: &Sidecar,
    preview_jpeg: Option<&[u8]>,
    fail_at: SaveStep,
) -> Result<(), SidecarError> {
    save_with(path, sidecar, preview_jpeg, Fault::At(fail_at))
}

/// Behaves as [`save`], but `KeepAside` fails after it has copied the
/// backup aside: the latest point at which that step can fail.
#[doc(hidden)]
pub fn save_failing_after_backup_kept_aside(
    path: &Path,
    sidecar: &Sidecar,
    preview_jpeg: Option<&[u8]>,
) -> Result<(), SidecarError> {
    save_with(path, sidecar, preview_jpeg, Fault::AfterBackupKeptAside)
}

fn save_with(
    path: &Path,
    sidecar: &Sidecar,
    preview_jpeg: Option<&[u8]>,
    fault: Fault,
) -> Result<(), SidecarError> {
    sidecar.validate().map_err(|err| match err {
        SidecarError::TooNew => SidecarError::TooNew,
        // Nothing on the disk is damaged: it is what was handed in.
        _ => SidecarError::Os(io::Error::new(
            ErrorKind::InvalidInput,
            "These edits are not in a state that can be saved.",
        )),
    })?;
    let json = serde_json::to_vec(sidecar).map_err(io::Error::from)?;
    if json.len() as u64 > MAX_EDIT_JSON_BYTES {
        // It could not be loaded again.
        return Err(SidecarError::Os(io::Error::new(
            ErrorKind::InvalidData,
            "The edits are too large to save.",
        )));
    }
    let preview = preview_jpeg.filter(|jpeg| jpeg.len() as u64 <= MAX_PREVIEW_BYTES);

    // 0. What is there now.
    let found = match read_one(path) {
        Ok(current) if current.lineage == sidecar.lineage => Found::Same,
        Ok(_) | Err(SidecarError::Corrupt) => Found::NotOurs,
        Err(err) if is_not_found(&err) => Found::Nothing,
        Err(err) => return Err(err),
    };
    // The same goes for the backup: one from a newer version, or one that
    // is there but cannot be read, is never replaced. A good one of other
    // edits is kept aside in step 2; a damaged one is worth nothing.
    let backup = backup_of(path);
    let backup_is_of_other_edits = match read_one(&backup) {
        Ok(old) => old.lineage != sidecar.lineage,
        Err(SidecarError::Corrupt) => false,
        Err(err) if is_not_found(&err) => false,
        Err(err) => return Err(err),
    };
    let mut temps = Temps::default();

    // 1. WriteTemp.
    let temp = with_suffix(path, &format!(".{}.tmp", random_hex(TEMP_HEX_DIGITS / 2)));
    let file = retrying(|| new_file(&temp))?;
    temps.0.push(temp.clone());
    write_container(file, &json, preview)?;
    if fault == Fault::At(SaveStep::WriteTemp) {
        return Err(made_to_fail("WriteTemp"));
    }

    // 2. KeepAside. Copies only: nothing that is there is moved or changed.
    let kept_main = match found {
        Found::NotOurs => Some(keep_main(path)?),
        Found::Nothing | Found::Same => None,
    };
    if fault == Fault::At(SaveStep::KeepAside) {
        return Err(made_to_fail("KeepAside"));
    }
    // Whatever the main file is, a good backup of other edits is about to
    // be the last copy of them in a place where saves replace it.
    if backup_is_of_other_edits {
        keep_backup(path, kept_main.as_deref())?;
    }
    if fault == Fault::AfterBackupKeptAside {
        return Err(made_to_fail("KeepAside, after the backup"));
    }

    // 3. CopyBackup.
    if fault == Fault::At(SaveStep::CopyBackup) {
        return Err(made_to_fail("CopyBackup"));
    }
    let backup_temp = match found {
        Found::Same => {
            let name = with_suffix(
                path,
                &format!(".bak.{}.tmp", random_hex(TEMP_HEX_DIGITS / 2)),
            );
            copy_new_from(|| File::open(path), &name, || temps.0.push(name.clone()))?;
            Some(name)
        }
        Found::Nothing | Found::NotOurs => None,
    };

    // 4. ReplaceBackup.
    if fault == Fault::At(SaveStep::ReplaceBackup) {
        return Err(made_to_fail("ReplaceBackup"));
    }
    if let Some(backup_temp) = &backup_temp {
        retrying(|| fs::rename(backup_temp, &backup))?;
        temps.done_with(backup_temp);
    }

    // 5. ReplaceMain.
    if fault == Fault::At(SaveStep::ReplaceMain) {
        return Err(made_to_fail("ReplaceMain"));
    }
    retrying(|| fs::rename(&temp, path))?;
    temps.done_with(&temp);
    sync_folder(path);
    Ok(())
}

#[cfg(test)]
mod retry_tests {
    use super::*;

    #[test]
    fn an_error_that_is_not_a_held_file_is_not_tried_again() {
        let mut calls = 0;
        let result: io::Result<()> = retrying(|| {
            calls += 1;
            Err(io::Error::new(ErrorKind::PermissionDenied, "no"))
        });
        assert!(result.is_err());
        assert_eq!(calls, 1);
    }

    #[test]
    fn a_step_that_works_is_run_once() {
        let mut calls = 0;
        let result = retrying(|| {
            calls += 1;
            Ok(calls)
        });
        assert_eq!(result.unwrap(), 1);
    }

    /// Windows says "held by another program" with these codes; the step
    /// is tried again, up to RETRIES more times, then the error stands.
    #[cfg(windows)]
    #[test]
    fn a_held_file_is_tried_again_then_the_error_stands() {
        let mut calls = 0;
        let result: io::Result<()> = retrying(|| {
            calls += 1;
            Err(io::Error::from_raw_os_error(32))
        });
        assert_eq!(result.unwrap_err().raw_os_error(), Some(32));
        assert_eq!(calls, RETRIES + 1);
    }
}

#[cfg(test)]
mod copy_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Gives some bytes, then (after `during` has run) an error.
    struct Breaks<'a> {
        sent: bool,
        during: Option<Box<dyn FnOnce() + 'a>>,
    }

    impl Read for Breaks<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !self.sent {
                self.sent = true;
                buf[..4].copy_from_slice(b"part");
                return Ok(4);
            }
            if let Some(during) = self.during.take() {
                during();
            }
            Err(io::Error::other("made to fail mid-copy"))
        }
    }

    #[test]
    fn a_copy_that_fails_is_emptied_and_left_not_removed() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("copy");
        let mut source = Some(Breaks {
            sent: false,
            during: None,
        });
        assert!(copy_new_from(|| Ok(source.take().unwrap()), &to, || {}).is_err());
        assert_eq!(fs::read(&to).unwrap(), b"");
    }

    /// An ordinary file put at the copy's name while it was being made
    /// is not ours to delete.
    #[test]
    fn a_file_swapped_in_during_a_failed_copy_is_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("copy");
        let swap = to.clone();
        let mut source = Some(Breaks {
            sent: false,
            during: Some(Box::new(move || {
                fs::rename(&swap, swap.with_extension("moved")).unwrap();
                fs::write(&swap, b"someone else's").unwrap();
            })),
        });
        assert!(copy_new_from(|| Ok(source.take().unwrap()), &to, || {}).is_err());
        assert_eq!(fs::read(&to).unwrap(), b"someone else's");
    }

    /// The emptied leftover keeps its name taken, so the next kept copy
    /// goes under the next free name and the original is untouched.
    #[test]
    fn an_emptied_leftover_does_not_block_the_next_kept_copy() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("Roll.tif.pedit");
        fs::write(&main, b"the original").unwrap();
        let leftover = replaced(&main, 1);
        let mut source = Some(Breaks {
            sent: false,
            during: None,
        });
        assert!(copy_new_from(|| Ok(source.take().unwrap()), &leftover, || {}).is_err());

        let kept = keep_main(&main).unwrap();
        assert_eq!(kept, replaced(&main, 2));
        assert_eq!(fs::read(&kept).unwrap(), b"the original");
        assert_eq!(fs::read(&main).unwrap(), b"the original");
        assert_eq!(fs::read(&leftover).unwrap(), b"");
        // Asked again, it reuses that copy and does not make another.
        assert_eq!(keep_main(&main).unwrap(), kept);
    }

    /// A retried fill leaves exactly the source, even after a longer
    /// earlier partial write.
    #[test]
    fn a_second_fill_leaves_exactly_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let mut copy = new_file(&dir.path().join("copy")).unwrap();
        fill(&mut copy, &mut &b"a much longer first try"[..]).unwrap();
        fill(&mut copy, &mut &b"short"[..]).unwrap();
        drop(copy);
        assert_eq!(fs::read(dir.path().join("copy")).unwrap(), b"short");
    }

    #[test]
    fn a_source_that_will_not_open_creates_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("copy");
        let mut created = false;
        let result = copy_new_from(
            || -> io::Result<&[u8]> { Err(io::Error::other("no")) },
            &to,
            || created = true,
        );
        assert!(result.is_err());
        assert!(!to.exists());
        assert!(!created);
    }

    /// The copy is announced as soon as it exists, so a failing copy can
    /// still be registered for removal.
    #[test]
    fn the_copy_is_announced_before_it_can_fail() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("copy");
        let mut created = false;
        let mut source = Some(Breaks {
            sent: false,
            during: None,
        });
        assert!(copy_new_from(|| Ok(source.take().unwrap()), &to, || created = true).is_err());
        assert!(created);
    }
}
