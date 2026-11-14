//! Putting a file in place without ever replacing one (R6-B1).
//!
//! A check that the name is free followed by a move leaves a moment in
//! which another file can arrive and be replaced. Here the system itself
//! refuses, in the same step as the move.

use crate::SourceStamp;
use crate::source::{stamp_at, stamp_of};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

/// What [`move_no_replace`] moved. `None` where the system would not say.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moved {
    /// The file that was at `from`.
    pub was: Option<SourceStamp>,
    /// The file now at `to`: the same file, or, where it had to be copied,
    /// the copy.
    pub now: Option<SourceStamp>,
}

/// Moves `from` to `to` unless something is at `to`: then
/// [`io::ErrorKind::AlreadyExists`], and both are left as they are.
///
/// Where the disk can't move without replacing (on the Mac, exFAT and FAT,
/// as on many USB drives), the file is copied into a new file made at `to`
/// only if there is none, then removed.
pub(crate) fn move_no_replace(from: &Path, to: &Path) -> io::Result<Moved> {
    match rename_excl(from, to) {
        Ok(()) => {
            // A move keeps the file's identity and modified time.
            let now = stamp_at(to);
            Ok(Moved { was: now, now })
        }
        Err(err) if unsupported(&err) => copy_into_new(from, to),
        Err(err) => Err(err),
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

/// Copies `from` into a file made at `to` only if there is none, then
/// removes `from`. Each removal is of the file this made or read, checked
/// by identity first.
fn copy_into_new(from: &Path, to: &Path) -> io::Result<Moved> {
    let mut src = File::open(from)?;
    let mut dst = OpenOptions::new().write(true).create_new(true).open(to)?;
    let copied = io::copy(&mut src, &mut dst).and_then(|_| dst.sync_all());
    let (made, read) = (stamp_of(&dst), stamp_of(&src));
    drop((src, dst));
    let (made, read) = (made.ok(), read.ok());
    let still = |path: &Path, stamp: Option<SourceStamp>| {
        stamp.is_some_and(|s| stamp_at(path).is_some_and(|now| now.is_same_file(&s)))
    };
    match copied {
        Ok(()) => {
            if still(from, read) {
                let _ = fs::remove_file(from);
            }
            Ok(Moved {
                was: read,
                now: made,
            })
        }
        Err(err) => {
            if still(to, made) {
                let _ = fs::remove_file(to);
            }
            Err(err)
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
        let got = copy_into_new(&from, &to);
        assert_eq!(got.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&from).unwrap(), b"new");
        assert_eq!(fs::read(&to).unwrap(), b"there");
        let free = dir.path().join("free");
        copy_into_new(&from, &free).unwrap();
        assert!(!from.exists());
        assert_eq!(fs::read(&free).unwrap(), b"new");
    }

    #[test]
    fn the_copy_reports_the_file_it_read_and_the_file_it_made() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("old"), dir.path().join("aside"));
        fs::write(&from, b"old").unwrap();
        let before = stamp_at(&from).unwrap();
        let moved = copy_into_new(&from, &to).unwrap();
        // Checked against what was agreed to (R6-B1, on exFAT): the file
        // read, not the copy, which is a new file.
        assert!(moved.was.unwrap().is_same_file(&before));
        assert!(moved.now.unwrap().is_same_file(&stamp_at(&to).unwrap()));
        assert!(!moved.now.unwrap().is_same_file(&before));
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
        let got = move_no_replace(&from, &to);
        assert_eq!(got.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&to).unwrap(), b"there");
        let free = dir.path().join("free");
        move_no_replace(&from, &free).unwrap();
        assert!(!from.exists());
        assert_eq!(fs::read(&free).unwrap(), b"new");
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
