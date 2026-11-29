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
    /// Auto found nothing credible to measure: every pixel bare light, or
    /// black, or nothing left once the holder is set aside.
    #[error("Auto couldn't find anything to measure in this scan.")]
    NothingToMeasure,
    /// A tile, level or row that the picture does not have was asked for.
    #[error("That part of the picture doesn't exist.")]
    OutOfRange,
    #[error("That would overwrite your original scan. Choose a different name or folder.")]
    WouldOverwriteScan,
    /// What is at the export's name is not an ordinary file (a pipe, a
    /// device, a folder, or a link to one): never looked into or replaced
    /// (S2-I3).
    #[error(
        "{} isn't an ordinary file, so it can't be replaced. Choose a different name.",
        name_of(.0)
    )]
    NotAnOrdinaryFile(std::path::PathBuf),
    #[error("Couldn't save to {0}. Check the disk has space and the folder can be written to.")]
    SaveFailed(std::path::PathBuf),
    #[error("That export size can't be used: {0}.")]
    BadExportSize(String),
    /// A toned photo (three channels after tone) in a greyscale profile:
    /// the toning would be lost (call C15).
    #[error("A toned photo needs a colour profile. Choose sRGB, Adobe RGB or another colour one.")]
    TonedNeedsColour,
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
    /// What is at the export's name now is not what the user agreed to
    /// (S2-F1): nothing there was agreed and something is, or the file
    /// agreed to replace has changed. Refused before anything is written.
    #[error(
        "{} changed after you chose where to export, so nothing was written. Export again to choose what to do.",
        name_of(.0)
    )]
    ConfirmAgain(std::path::PathBuf),
    /// A copy into place failed after it had made its file (S2-F2): on a
    /// disk that can't move without replacing. The file was left, emptied
    /// through its own handle if possible; nothing is deleted by name.
    #[error("{}", left_incomplete(dest, *emptied))]
    LeftIncomplete {
        dest: std::path::PathBuf,
        /// The file left could be emptied.
        emptied: bool,
    },
    /// Every name a replaced file can be kept under is taken (S2-F3).
    #[error(
        "There are already 1,000 kept copies of {} (files ending .replaced). Delete some, or export under a new name.",
        name_of(.0)
    )]
    TooManyKept(std::path::PathBuf),
}

/// The file name of `path`, for messages; the whole path if it has none.
pub(crate) fn name_of(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn left_incomplete(dest: &std::path::Path, emptied: bool) -> String {
    let what = if emptied { "an empty" } else { "an incomplete" };
    format!(
        "Couldn't finish saving {}: {what} file was left with that name. Delete it, or export under a new name.",
        name_of(dest)
    )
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
