//! Putting a file in place without ever replacing one (R6-B1).
//!
//! A check that the name is free followed by a move leaves a moment in
//! which another file can arrive and be replaced. Here the system itself
//! refuses, in the same step as the move.
//!
//! Nothing here deletes a file. A delete by name, after any check, can
//! reach a file that arrived at that name in between (the closure check).

use crate::SourceStamp;
use crate::source::stamp_at;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Moves `from` to `to` unless something is at `to`: then
/// [`io::ErrorKind::AlreadyExists`], and both are left as they are.
/// [`io::ErrorKind::Unsupported`] where the disk can't move without
/// replacing (on the Mac, exFAT and FAT, as on many USB drives).
///
/// The file moved, as it is at `to`; `None` where the system won't say.
pub fn move_no_replace(from: &Path, to: &Path) -> io::Result<Option<SourceStamp>> {
    match rename_excl(from, to) {
        // A move keeps the file's identity and modified time.
        Ok(()) => Ok(stamp_at(to)),
        Err(err) if unsupported(&err) => Err(io::Error::new(io::ErrorKind::Unsupported, err)),
        Err(err) => Err(err),
    }
}

/// How [`put_in_place`] did it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placed {
    /// `from` is now at `to`.
    Moved,
    /// `from` was copied, and is still there for the caller.
    Copied,
}

/// What a failed [`put_in_place`] left at `to` (S2-F2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    /// No file was made there: the name was taken first, or making it
    /// failed.
    Nothing,
    /// A file was made and then emptied through its own handle.
    Emptied,
    /// A file was made and could not be emptied: part of `from` may be in
    /// it.
    Incomplete,
}

/// Why [`put_in_place`] failed, and what it left at `to`.
#[derive(Debug)]
pub struct NotPlaced {
    pub err: io::Error,
    pub left: Left,
}

impl NotPlaced {
    fn nothing(err: io::Error) -> Self {
        NotPlaced {
            err,
            left: Left::Nothing,
        }
    }
}

/// Puts `from`, a file the caller made, at `to` unless something is at `to`
/// ([`io::ErrorKind::AlreadyExists`]). Where the disk can't move without
/// replacing, `from` is copied into a new file made at `to` instead.
///
/// `failing_copy` (tests only): copy, as such a disk would, from a source
/// whose reads fail after the new file is made.
pub(crate) fn put_in_place(
    from: &Path,
    to: &Path,
    failing_copy: bool,
) -> Result<Placed, NotPlaced> {
    if failing_copy {
        // A folder opens for reading on Unix and fails at the first read.
        let folder = match from.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        return copy_into_new(folder, to).map(|()| Placed::Copied);
    }
    match move_no_replace(from, to) {
        Ok(_) => Ok(Placed::Moved),
        Err(err) if err.kind() == io::ErrorKind::Unsupported => {
            copy_into_new(from, to).map(|()| Placed::Copied)
        }
        Err(err) => Err(NotPlaced::nothing(err)),
    }
}

/// The system's own move that refuses an existing `to`.
#[cfg(target_os = "macos")]
fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: two NUL-terminated paths that outlive the call.
    let done = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    if done == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The system's own move that refuses an existing `to`: `MoveFileExW`
/// without `MOVEFILE_REPLACE_EXISTING`, so on the same volume only.
#[cfg(windows)]
fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
    let (from, to) = (wide(from), wide(to));
    // SAFETY: two NUL-terminated wide strings that outlive the call.
    let done = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) };
    if done != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(target_os = "macos")]
fn unsupported(err: &io::Error) -> bool {
    matches!(
        err.raw_os_error(),
        Some(libc::ENOTSUP | libc::EOPNOTSUPP | libc::EINVAL)
    )
}

#[cfg(windows)]
fn unsupported(_err: &io::Error) -> bool {
    false
}

/// Copies `from` into a file made at `to` only if there is none. If the
/// copy fails part-way, the file made is emptied through its own handle
/// and left: removing it by name could remove a file that took its place.
/// The failure says whether a file was made, and whether it was emptied.
pub fn copy_into_new(from: &Path, to: &Path) -> Result<(), NotPlaced> {
    let mut src = File::open(from).map_err(NotPlaced::nothing)?;
    copy_reader_into_new(&mut src, to)
}

/// As [`copy_into_new`], from an open file or other reader the caller
/// owns (S2-A1): nothing is opened again by name, so a file put at the
/// source's name in between is never read.
pub fn copy_reader_into_new(src: &mut impl io::Read, to: &Path) -> Result<(), NotPlaced> {
    let mut dst = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(NotPlaced::nothing)?;
    let copied = io::copy(src, &mut dst).and_then(|_| dst.sync_all());
    match copied {
        Ok(()) => Ok(()),
        Err(err) => {
            let left = match dst.set_len(0) {
                Ok(()) => Left::Emptied,
                Err(_) => Left::Incomplete,
            };
            Err(NotPlaced { err, left })
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::fs;

    #[test]
    fn a_file_already_there_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("new"), dir.path().join("there"));
        fs::write(&from, b"new").unwrap();
        fs::write(&to, b"there").unwrap();
        let got = move_no_replace(&from, &to);
        assert_eq!(got.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&from).unwrap(), b"new");
        assert_eq!(fs::read(&to).unwrap(), b"there");
    }

    #[test]
    fn the_copy_never_replaces_either() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("new"), dir.path().join("there"));
        fs::write(&from, b"new").unwrap();
        fs::write(&to, b"there").unwrap();
        let got = copy_into_new(&from, &to).unwrap_err();
        assert_eq!(got.err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(got.left, Left::Nothing);
        assert_eq!(fs::read(&from).unwrap(), b"new");
        assert_eq!(fs::read(&to).unwrap(), b"there");
    }

    #[test]
    fn the_copy_never_removes_its_source() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("new"), dir.path().join("free"));
        fs::write(&from, b"new").unwrap();
        copy_into_new(&from, &to).unwrap();
        // A delete by name could reach a file that arrived there after
        // any check (R6-B1, the closure check); the caller owns `from`.
        assert_eq!(fs::read(&from).unwrap(), b"new");
        assert_eq!(fs::read(&to).unwrap(), b"new");
    }

    /// Run by hand on another kind of disk (an exFAT USB drive, say):
    /// `PE_INSTALL_DIR=/Volumes/X cargo test -p pe-engine --lib
    /// install_on_the_given_disk -- --ignored`.
    #[test]
    #[ignore = "needs PE_INSTALL_DIR"]
    fn install_on_the_given_disk() {
        let base = std::env::var_os("PE_INSTALL_DIR").expect("PE_INSTALL_DIR");
        let dir = tempfile::tempdir_in(base).unwrap();
        let (from, to) = (dir.path().join("new"), dir.path().join("there"));
        fs::write(&from, b"new").unwrap();
        fs::write(&to, b"there").unwrap();
        let got = put_in_place(&from, &to, false);
        assert_eq!(got.unwrap_err().err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&to).unwrap(), b"there");
        let free = dir.path().join("free");
        put_in_place(&from, &free, false).unwrap();
        assert_eq!(fs::read(&free).unwrap(), b"new");
        // A move, or on a disk that can't, a copy with `from` left.
        let other = dir.path().join("other");
        match move_no_replace(&free, &other) {
            Ok(_) => eprintln!("this disk moves without replacing"),
            Err(err) => {
                assert_eq!(err.kind(), io::ErrorKind::Unsupported);
                eprintln!("this disk can't move without replacing: copies");
                assert_eq!(fs::read(&free).unwrap(), b"new");
            }
        }
    }

    /// Run by hand with `PE_SMALL_DISK` on a disk with under 8 MB free:
    /// a copy that runs out of space empties its own file and leaves it,
    /// and its source.
    #[test]
    #[ignore = "needs PE_SMALL_DISK"]
    fn a_failed_copy_leaves_its_own_file_empty() {
        let small = std::env::var_os("PE_SMALL_DISK").expect("PE_SMALL_DISK");
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("big");
        fs::write(&from, vec![7u8; 8 << 20]).unwrap();
        let to = Path::new(&small).join("copy");
        let got = copy_into_new(&from, &to);
        let Err(failed) = got else {
            panic!("the copy fitted")
        };
        eprintln!(
            "copy_into_new failed: {} ({:?} left); the export reports: {}",
            failed.err,
            failed.left,
            crate::EngineError::LeftIncomplete {
                dest: to.clone(),
                emptied: failed.left == Left::Emptied,
            }
        );
        assert_eq!(failed.left, Left::Emptied);
        assert_eq!(fs::read(&from).unwrap().len(), 8 << 20);
        assert_eq!(fs::metadata(&to).unwrap().len(), 0);
    }

    /// S2-F2 (R-C7): a failed copy says whether it made its file, so the
    /// export can name what it left. On Unix a folder opens for reading and
    /// fails at the first read, after the new file has been made.
    #[cfg(unix)]
    #[test]
    fn a_failed_copy_says_whether_it_made_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a folder");
        fs::create_dir(&folder).unwrap();
        // Made, then the read failed: emptied and left.
        let to = dir.path().join("made");
        let failed = copy_into_new(&folder, &to).unwrap_err();
        assert_eq!(failed.left, Left::Emptied);
        assert_eq!(fs::metadata(&to).unwrap().len(), 0);
        // The name taken first: nothing made, the file there untouched.
        let taken = dir.path().join("taken");
        fs::write(&taken, b"theirs").unwrap();
        let failed = copy_into_new(&folder, &taken).unwrap_err();
        assert_eq!(failed.left, Left::Nothing);
        assert_eq!(fs::read(&taken).unwrap(), b"theirs");
        // No source: nothing made.
        let none = dir.path().join("none");
        let failed = copy_into_new(&dir.path().join("missing"), &none).unwrap_err();
        assert_eq!(failed.left, Left::Nothing);
        assert!(!none.exists());
    }

    #[test]
    fn a_free_name_is_moved_to() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("new"), dir.path().join("free"));
        fs::write(&from, b"new").unwrap();
        move_no_replace(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(fs::read(&to).unwrap(), b"new");
    }
}
