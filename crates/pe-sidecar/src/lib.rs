//! The sidecar: the file beside a scan that holds everything decided about
//! the photo (its versions, each an edit document) and a small preview.
//!
//! Two promises are kept here and nowhere else:
//!
//! - **Nothing invalid comes off the disk.** Every sidecar that is loaded
//!   has passed [`Sidecar::validate`]; reading the JSON is never enough.
//! - **A save never loses the last good copy.** At every instant, and after
//!   a failure at any step, at least one of the sidecar and its backup
//!   (`.bak`) loads and validates, provided one did before the save began.
//!   See [`save`].

mod container;
mod format;
mod hidden;
mod migrate;
mod store;

#[doc(hidden)]
pub use container::container_is_acceptable;
pub use format::{
    FORMAT_VERSION, MAX_CENTRAL_DIRECTORY_BYTES, MAX_EDIT_JSON_BYTES, MAX_ENTRY_NAME_BYTES,
    MAX_PREVIEW_BYTES, MAX_SAVE_COUNT, MAX_SUPERSEDES, MAX_ZIP_ENTRIES, Sidecar, Version, matches,
};
pub use hidden::{create_new_hidden, hide_edits_files_in, is_edits_file_name, is_hidden};
pub use store::{
    Loaded, SaveStep, fallback_path, find_orphan, load, load_main_only, load_preview, retrying,
    save, save_failing_after_backup_kept_aside, save_failing_at, set_aside, sidecar_path,
};

/// Every message is a plain sentence that can be shown to the user.
#[derive(Debug, thiserror::Error)]
pub enum SidecarError {
    #[error(
        "These edits were made by a newer version of PhotoEditor. Update the app to open them."
    )]
    TooNew,
    #[error("The edits file is damaged and no backup could be read.")]
    Corrupt,
    #[error("A photo must keep at least one version.")]
    LastVersion,
    #[error(transparent)]
    Os(#[from] std::io::Error),
}
