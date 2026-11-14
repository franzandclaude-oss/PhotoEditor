//! The one error type of this crate. Every message is a plain sentence that
//! can be shown to the user as it is.

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Io(#[from] pe_io::IoError),
    #[error(transparent)]
    Color(#[from] pe_color::ColorError),
    #[error("There isn't enough memory free for this ({needed_mb} MB needed).")]
    TooLarge { needed_mb: u64 },
    #[error("This file changed while it was being read. Open it again.")]
    SourceChanged,
    #[error("Cancelled.")]
    Cancelled,
    /// A tile, level or row that the picture does not have was asked for.
    #[error("That part of the picture doesn't exist.")]
    OutOfRange,
    #[error("That would overwrite your original scan. Choose a different name or folder.")]
    WouldOverwriteScan,
    #[error("Couldn't save to {0}. Check the disk has space and the folder can be written to.")]
    SaveFailed(std::path::PathBuf),
    #[error("That export size can't be used: {0}.")]
    BadExportSize(String),
    /// Replace on a disk that can't move a file without replacing (on the
    /// Mac, exFAT and FAT): refused before anything is changed (R6-B1).
    #[error(
        "This disk can't replace {} safely. Export under a new name, or move the old file away first.",
        .0.display()
    )]
    CantReplaceHere(std::path::PathBuf),
    /// A file arrived at the export's name while it was being made (R6-B1).
    /// Nothing was overwritten; `kept_at` is where the file that was there
    /// is, if it could not be put back.
    #[error("{}", destination_changed(dest, kept_at.as_deref()))]
    DestinationChanged {
        dest: std::path::PathBuf,
        kept_at: Option<std::path::PathBuf>,
    },
}

fn destination_changed(dest: &std::path::Path, kept_at: Option<&std::path::Path>) -> String {
    let first = format!(
        "Another file arrived at {} while exporting, so nothing was replaced. Export again to choose what to do.",
        dest.display()
    );
    match kept_at {
        Some(kept) => format!(
            "{first} The file that was there is kept as {}.",
            kept.display()
        ),
        None => first,
    }
}

impl From<std::io::Error> for EngineError {
    fn from(err: std::io::Error) -> Self {
        EngineError::Io(pe_io::IoError::Os(err))
    }
}

impl EngineError {
    /// `TooLarge` for a need of `bytes`, in whole megabytes, rounded up.
    pub(crate) fn too_large(bytes: u64) -> Self {
        EngineError::TooLarge {
            needed_mb: bytes.div_ceil(1 << 20),
        }
    }

    /// `TooLarge` for a size that does not even fit in 64 bits.
    pub(crate) fn beyond_counting() -> Self {
        Self::too_large(u64::MAX)
    }
}
