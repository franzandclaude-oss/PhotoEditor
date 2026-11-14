//! The folders the app keeps its own files in, asked of the operating
//! system directly. (The `directories` crate is not used: one of its
//! dependencies has a licence outside the allow-list.)

use std::path::PathBuf;

/// The app's folder name inside each of the system's folders.
const APP_FOLDER: &str = "PhotoEditor";

/// Where the app's own files live. Nothing is created by asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppDirs {
    /// Settings, and what is remembered per folder of scans.
    pub config: PathBuf,
    /// Things that can be made again, such as thumbnails.
    pub cache: PathBuf,
    /// Edits for scans whose own folder cannot be written to.
    pub data: PathBuf,
    /// Where exports are offered first. Follows OneDrive on Windows.
    pub documents: PathBuf,
}

/// The app's folders on this computer.
///
/// Windows: RoamingAppData (config, data), LocalAppData (cache) and
/// Documents. macOS and others: `~/Library/Application Support`,
/// `~/Library/Caches` and `~/Documents`. Each with a `PhotoEditor` folder
/// inside. If the system will not say, the folders are placed under the
/// current folder, so that the app still starts.
pub fn app_dirs() -> AppDirs {
    let (config, cache, data, documents) = system_dirs();
    AppDirs {
        config: config.join(APP_FOLDER),
        cache: cache.join(APP_FOLDER),
        data: data.join(APP_FOLDER),
        documents: documents.join(APP_FOLDER),
    }
}

#[cfg(windows)]
fn system_dirs() -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Documents, FOLDERID_LocalAppData, FOLDERID_RoamingAppData,
    };

    let home = || {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    };
    let from_env = |name: &str, under_home: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(under_home))
    };
    let roaming = known_folder(&FOLDERID_RoamingAppData)
        .unwrap_or_else(|| from_env("APPDATA", "AppData\\Roaming"));
    let local = known_folder(&FOLDERID_LocalAppData)
        .unwrap_or_else(|| from_env("LOCALAPPDATA", "AppData\\Local"));
    let documents = known_folder(&FOLDERID_Documents).unwrap_or_else(|| home().join("Documents"));
    (roaming.clone(), local, roaming, documents)
}

/// The path of one of Windows's known folders, if Windows gives it.
#[cfg(windows)]
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;

    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: `id` points to a valid GUID and `text` to a pointer the call
    // fills in. No flags and no user token are given.
    let result = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut text) };
    let path = if result >= 0 && !text.is_null() {
        // SAFETY: on success `text` is a NUL-terminated UTF-16 string, so
        // every offset up to and including the NUL can be read.
        let wide = unsafe {
            let mut len = 0usize;
            while *text.add(len) != 0 {
                len += 1;
            }
            std::slice::from_raw_parts(text, len)
        };
        Some(PathBuf::from(OsString::from_wide(wide)))
    } else {
        None
    };
    // SAFETY: the string was allocated by the call and must be freed with
    // CoTaskMemFree, whether or not the call succeeded; null is allowed.
    unsafe { CoTaskMemFree(text.cast()) };
    path.filter(|path| !path.as_os_str().is_empty())
}

#[cfg(not(windows))]
fn system_dirs() -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| !home.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    let support = home.join("Library").join("Application Support");
    (
        support.clone(),
        home.join("Library").join("Caches"),
        support,
        home.join("Documents"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_folder_is_the_apps_own_and_absolute() {
        let dirs = app_dirs();
        for dir in [&dirs.config, &dirs.cache, &dirs.data, &dirs.documents] {
            assert!(dir.ends_with(APP_FOLDER), "{dir:?}");
            assert!(dir.is_absolute(), "{dir:?}");
        }
    }

    #[test]
    fn the_cache_is_kept_apart_from_what_must_last() {
        let dirs = app_dirs();
        assert_ne!(dirs.cache, dirs.data);
        assert_ne!(dirs.cache, dirs.config);
    }
}
