//! Keeping the edits files out of sight (Ste, 28 November: "I just don't
//! like the mess of seeing all the files").
//!
//! The files keep their names and their place beside the scan, so that a
//! folder copied between the Mac and the PC still carries its edits. Each
//! is marked hidden with the system's own mark: the hidden attribute on
//! Windows, the Finder's hidden flag (`UF_HIDDEN`) on the Mac. Elsewhere
//! nothing is marked.
//!
//! - Every file of the family is **made** hidden ([`create_new_hidden`]),
//!   so nothing shows even for a moment; a rename keeps the mark.
//! - A mark can be lost on the way (a folder zipped by the Google Drive
//!   website and unzipped again), so [`hide_edits_files_in`] marks the
//!   visible ones whenever a folder is listed.
//!
//! Hiding is a courtesy: a mark that cannot be set never stops a save, and
//! setting one changes nothing else about the file (not its content, not
//! its modified time).

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

// The Finder's hidden flag (`<sys/stat.h>`).
#[cfg(target_os = "macos")]
use libc::UF_HIDDEN;

/// Hex digits in the name of a save's temporary file.
const TEMP_HEX_DIGITS: usize = 16;

/// Whether `name` is one of the edits files the program makes beside a
/// scan: `<scan>.pedit`, its `.bak`, a kept `.replaced[.n][.bak]` copy, or a
/// save's temporary `.pedit[.bak].<16 hex>.tmp`. A scan's own name never
/// matches.
pub fn is_edits_file_name(name: &str) -> bool {
    let Some(at) = name.rfind(".pedit") else {
        return false;
    };
    if at == 0 {
        return false;
    }
    let rest = &name[at + ".pedit".len()..];
    if rest.is_empty() || rest == ".bak" {
        return true;
    }
    if let Some(after) = rest.strip_prefix(".replaced") {
        let after = after.strip_suffix(".bak").unwrap_or(after);
        return match after.strip_prefix('.') {
            None => after.is_empty(),
            Some(n) => !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()),
        };
    }
    // A save's temporary file, of the sidecar or of its backup.
    let temp = rest.strip_prefix(".bak").unwrap_or(rest);
    temp.strip_prefix('.')
        .and_then(|after| after.strip_suffix(".tmp"))
        .is_some_and(|hex| {
            hex.len() == TEMP_HEX_DIGITS && hex.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// Whether the file at `path` carries the system's hidden mark. Links are
/// not followed. Always `false` where the program sets no mark.
pub fn is_hidden(path: &Path) -> io::Result<bool> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
        Ok(meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        Ok(meta.st_flags() & UF_HIDDEN != 0)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = meta;
        Ok(false)
    }
}

/// Creates the file at `path`, which must not exist (`create_new`), for
/// writing, already hidden. On the Mac the mark is set straight after the
/// file is made, through its own handle; if it cannot be set the file is
/// still made.
pub fn create_new_hidden(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
        options.attributes(FILE_ATTRIBUTE_HIDDEN);
    }
    let file = options.open(path)?;
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor belongs to `file`, which is open.
        let _ = unsafe { libc::fchflags(file.as_raw_fd(), UF_HIDDEN) };
    }
    Ok(file)
}

/// Marks hidden every visible edits file in `folder` (by
/// [`is_edits_file_name`]). Only plain files are marked: a link is not
/// followed and a folder is left alone, whatever its name. A folder that
/// cannot be read, or a file that cannot be marked, is passed over.
pub fn hide_edits_files_in(folder: &Path) {
    if !cfg!(any(windows, target_os = "macos")) {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let named_ours = entry.file_name().to_str().is_some_and(is_edits_file_name);
        // The listing's own type: a link is a link here, not what it
        // points to.
        let plain_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        if named_ours && plain_file && is_hidden(&entry.path()).is_ok_and(|hidden| !hidden) {
            let _ = hide(&entry.path());
        }
    }
}

/// Sets the hidden mark on the plain file at `path`, through a handle that
/// does not follow links, keeping every other attribute and flag.
#[cfg(windows)]
fn hide(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_BASIC_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES, FileBasicInfo,
        GetFileInformationByHandleEx, SetFileInformationByHandle,
    };

    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let size = std::mem::size_of::<FILE_BASIC_INFO>() as u32;
    // SAFETY: all-zero is a valid FILE_BASIC_INFO.
    let mut info: FILE_BASIC_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open for reading attributes, and `info` is a
    // FILE_BASIC_INFO of the size given.
    let read = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&raw mut info).cast(),
            size,
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.FileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Ok(());
    }
    // A time of zero means "leave it as it is".
    let set = FILE_BASIC_INFO {
        CreationTime: 0,
        LastAccessTime: 0,
        LastWriteTime: 0,
        ChangeTime: 0,
        FileAttributes: info.FileAttributes | FILE_ATTRIBUTE_HIDDEN,
    };
    // SAFETY: the handle is open for writing attributes, and `set` is a
    // FILE_BASIC_INFO of the size given.
    let written = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileBasicInfo,
            (&raw const set).cast(),
            size,
        )
    };
    if written == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Sets the hidden mark on the plain file at `path`, through a handle that
/// does not follow links, keeping every other flag.
#[cfg(target_os = "macos")]
fn hide(path: &Path) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    use std::os::macos::fs::MetadataExt;
    use std::os::unix::fs::OpenOptionsExt;

    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Ok(());
    }
    // SAFETY: the descriptor belongs to `file`, which is open.
    if unsafe { libc::fchflags(file.as_raw_fd(), meta.st_flags() | UF_HIDDEN) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn hide(_path: &Path) -> io::Result<()> {
    Ok(())
}
