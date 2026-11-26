//! The opened scan file, and what it looked like when it was opened.
//!
//! The open sequence opens the scan once and reads header, fingerprint and
//! pixels through that one handle, so a file swapped in under the same name
//! part-way through cannot be mixed with the one that was opened.

use crate::fingerprint::sample_hash;
use crate::{EngineError, Fingerprint};
use pe_io::{PageInfo, ScanMeta, TiffSource};
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

/// Size, modified time and file identity (volume and file index on Windows,
/// device and inode elsewhere) of an open file.
///
/// `==` compares the values as they are, for tests and records; whether two
/// stamps describe the same, unchanged file is [`SourceStamp::is_same_file`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceStamp {
    pub len: u64,
    /// Milliseconds since 1970; `None` where the system does not say.
    pub modified_ms: Option<i64>,
    pub file_id: Option<(u64, u64)>,
}

impl SourceStamp {
    /// Whether both describe the same file, unchanged. A modified time or
    /// identity the system did not report never counts as the same (IH-11):
    /// otherwise length alone would decide.
    pub fn is_same_file(&self, other: &SourceStamp) -> bool {
        let known = |s: &SourceStamp| s.modified_ms.is_some() && s.file_id.is_some();
        known(self) && known(other) && self == other
    }
}

/// What the header says, before any pixels are read.
#[derive(Debug, Clone, PartialEq)]
pub struct ScanHeader {
    pub image: PageInfo,
    pub ir: Option<PageInfo>,
    pub meta: ScanMeta,
}

/// One read-only handle on the scan. Everything the open sequence reads goes
/// through it.
#[derive(Debug)]
pub struct SourceFile {
    file: File,
    path: PathBuf,
}

/// The reader the TIFF code is given: the one handle, buffered.
pub(crate) type Reader<'a> = BufReader<&'a File>;

impl SourceFile {
    /// Opens the file for reading only.
    pub fn open(path: &Path) -> Result<Self, EngineError> {
        Ok(SourceFile {
            file: File::open(path)?,
            path: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What the file looks like now. Taken from the handle, not the path.
    pub fn stamp(&self) -> io::Result<SourceStamp> {
        stamp_of(&self.file)
    }

    /// Reads and validates the structure of the file. No pixels are read.
    pub fn header(&mut self) -> Result<ScanHeader, EngineError> {
        let tiff = self.tiff()?;
        Ok(header_of(&tiff))
    }

    /// The fast fingerprint of the file (see `fingerprint.rs` for its limits).
    pub fn fingerprint(&mut self, width: u32, height: u32) -> io::Result<Fingerprint> {
        let file_len = self.file.metadata()?.len();
        let sample_hash = sample_hash(&mut &self.file, file_len)?;
        Ok(Fingerprint {
            file_len,
            width,
            height,
            sample_hash,
        })
    }

    /// A TIFF reader on this handle.
    pub(crate) fn tiff(&mut self) -> Result<TiffSource<Reader<'_>>, EngineError> {
        Ok(TiffSource::open(BufReader::with_capacity(
            64 * 1024,
            &self.file,
        ))?)
    }
}

pub(crate) fn header_of<R: io::Read + io::Seek>(tiff: &TiffSource<R>) -> ScanHeader {
    ScanHeader {
        image: tiff.image_page().clone(),
        ir: tiff.ir_page().cloned(),
        meta: tiff.meta().clone(),
    }
}

/// What the file at `path` looks like now: `None` if there is none there,
/// it can't be opened, or it isn't an ordinary file (a pipe, a device, a
/// folder). Never waits (S2-I3): on Unix the open doesn't block, as opening
/// a pipe with no writer would, and it is the handle opened that is
/// checked, so nothing put at `path` after a look by name can make it wait.
pub(crate) fn stamp_at(path: &Path) -> Option<SourceStamp> {
    let file = open_without_waiting(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    stamp_of(&file).ok()
}

/// Opens `path` to read without waiting for anything: on Unix with
/// `O_NONBLOCK`, which leaves an ordinary file as it is.
#[cfg(unix)]
pub fn open_without_waiting(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

/// Windows has no pipes in folders; a device name gives a handle that
/// isn't an ordinary file, and is refused by the caller.
#[cfg(not(unix))]
pub fn open_without_waiting(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// [`open_without_waiting`], refusing a link at `path` rather than
/// following it: on Unix with `O_NOFOLLOW` as well. For readers that skip
/// links when they list a folder (the presets, S2-A2), so a link put at a
/// listed name afterwards isn't followed either.
#[cfg(unix)]
pub fn open_without_waiting_or_following(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
}

/// On Windows a link needs rights a user's folder doesn't give by default;
/// the caller checks that the handle is an ordinary file all the same.
#[cfg(not(unix))]
pub fn open_without_waiting_or_following(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// Opens the ordinary file at `path` to read and rewrite it in place,
/// refusing a link there rather than following it. For a file the app
/// owns and keeps up to date by rewriting (the thumbnail cache): never
/// created, replaced or deleted here, and nothing outside it is touched.
#[cfg(unix)]
pub fn open_to_rewrite_without_following(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    // `O_NOFOLLOW` refuses a link at the name; `O_NONBLOCK` keeps a pipe
    // from making the open wait. What was opened is checked through the
    // handle, so nothing can change between the check and the use.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)?;
    refuse_unless_ordinary(file)
}

/// On Windows the file is opened as itself even if it is a link
/// (`FILE_FLAG_OPEN_REPARSE_POINT`), and refused if it is one.
#[cfg(windows)]
pub fn open_to_rewrite_without_following(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    refuse_unless_ordinary(file)
}

#[cfg(not(any(unix, windows)))]
pub fn open_to_rewrite_without_following(_path: &Path) -> io::Result<File> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// The handle must be an ordinary file (not a folder, a device or a pipe),
/// and on Windows not a link.
fn refuse_unless_ordinary(file: File) -> io::Result<File> {
    let meta = file.metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a link, not an ordinary file",
            ));
        }
    }
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not an ordinary file",
        ));
    }
    // On Unix a hard link is an ordinary file with a second name, so the
    // handle cannot tell it from a link to a file elsewhere: refuse any
    // file with other than exactly one name. (On Windows hard links are
    // not checked; left as is.)
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a file with more than one hard link",
            ));
        }
    }
    Ok(file)
}

pub(crate) fn stamp_of(file: &File) -> io::Result<SourceStamp> {
    let meta = file.metadata()?;
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(|time| match time.duration_since(UNIX_EPOCH) {
            Ok(after) => i64::try_from(after.as_millis()).ok(),
            Err(before) => i64::try_from(before.duration().as_millis())
                .ok()
                .map(|ms| -ms),
        });
    Ok(SourceStamp {
        len: meta.len(),
        modified_ms,
        file_id: file_id(file, &meta),
    })
}

#[cfg(unix)]
fn file_id(_file: &File, meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn file_id(file: &File, _meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    let info = winapi_util::file::information(file).ok()?;
    Some((info.volume_serial_number(), info.file_index()))
}

#[cfg(not(any(unix, windows)))]
fn file_id(_file: &File, _meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    None
}

/// Whole-file blake3 (hex), in 1 MiB blocks, of the file at `path`, **only
/// if it is the file described by `expected`**: identity, length and
/// modified time are compared before the first block and again after the
/// last. `Err(SourceChanged)` if they differ either time. `Ok(None)` when
/// cancelled.
pub fn hash_source(
    path: &Path,
    expected: SourceStamp,
    cancel: &AtomicBool,
) -> Result<Option<String>, EngineError> {
    hash_source_hooked(path, expected, cancel, &|_| {})
}

/// `hash_source`, calling `after_block` with the number of bytes hashed so
/// far after each block. For tests that need the file to change mid-read.
#[doc(hidden)]
pub fn hash_source_hooked(
    path: &Path,
    expected: SourceStamp,
    cancel: &AtomicBool,
    after_block: &dyn Fn(u64),
) -> Result<Option<String>, EngineError> {
    const BLOCK: usize = 1 << 20;
    let mut file = File::open(path)?;
    if !stamp_of(&file)?.is_same_file(&expected) {
        return Err(EngineError::SourceChanged);
    }
    let mut hasher = blake3::Hasher::new();
    let mut block = vec![0u8; BLOCK];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        // Fill the block, so that blocks are 1 MiB whatever the system
        // returns per read.
        let mut filled = 0;
        while filled < BLOCK {
            match file.read(&mut block[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
        if filled == 0 {
            break;
        }
        hasher.update(&block[..filled]);
        done += filled as u64;
        after_block(done);
    }
    if !stamp_of(&file)?.is_same_file(&expected) {
        return Err(EngineError::SourceChanged);
    }
    Ok(Some(hasher.finalize().to_hex().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: Option<(u64, u64)> = Some((1, 42));

    #[test]
    fn an_ordinary_file_opens_to_rewrite() {
        use std::io::{Read, Seek, SeekFrom, Write};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, b"abc").unwrap();
        let mut file = open_to_rewrite_without_following(&path).unwrap();
        let mut got = String::new();
        file.read_to_string(&mut got).unwrap();
        assert_eq!(got, "abc");
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(b"xyz").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"xyz");
    }

    #[test]
    fn a_missing_file_is_not_created_to_rewrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("none.bin");
        assert_eq!(
            open_to_rewrite_without_following(&path).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(!path.exists());
    }

    #[test]
    fn a_folder_is_not_opened_to_rewrite() {
        let dir = tempfile::tempdir().unwrap();
        assert!(open_to_rewrite_without_following(dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed_to_rewrite() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside.bin");
        std::fs::write(&outside, b"keep").unwrap();
        let link = dir.path().join("link.bin");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(open_to_rewrite_without_following(&link).is_err());
        assert_eq!(std::fs::read(&outside).unwrap(), b"keep");
    }

    #[cfg(unix)]
    #[test]
    fn a_hard_linked_file_is_refused_to_rewrite() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = dir.path().join("elsewhere.bin");
        std::fs::write(&elsewhere, b"keep").unwrap();
        let entry = dir.path().join("entry.bin");
        std::fs::hard_link(&elsewhere, &entry).unwrap();
        assert!(open_to_rewrite_without_following(&entry).is_err());
        assert_eq!(std::fs::read(&elsewhere).unwrap(), b"keep");
    }

    fn stamp(modified_ms: Option<i64>, file_id: Option<(u64, u64)>) -> SourceStamp {
        SourceStamp {
            len: 100,
            modified_ms,
            file_id,
        }
    }

    #[test]
    fn a_detail_the_system_does_not_report_never_counts_as_the_same() {
        // IH-11: with no time or no identity, length alone would decide.
        let full = stamp(Some(5), ID);
        assert!(full.is_same_file(&full));
        for partial in [stamp(None, ID), stamp(Some(5), None), stamp(None, None)] {
            assert!(!partial.is_same_file(&partial), "{partial:?}");
            assert!(!partial.is_same_file(&full), "{partial:?}");
            assert!(!full.is_same_file(&partial), "{partial:?}");
        }
        // Any reported difference still counts.
        assert!(!full.is_same_file(&stamp(Some(6), ID)));
        assert!(!full.is_same_file(&stamp(Some(5), Some((1, 43)))));
        assert!(!full.is_same_file(&SourceStamp { len: 101, ..full }));
    }
}
