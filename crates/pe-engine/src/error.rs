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
