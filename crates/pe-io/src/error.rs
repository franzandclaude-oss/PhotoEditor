//! The one error type of this crate. Every message is a plain sentence that
//! can be shown to the user as it is.

use std::io;

#[derive(Debug, thiserror::Error)]
pub enum IoError {
    #[error("This file can't be read ({0}).")]
    Read(String),
    #[error("This kind of TIFF isn't supported: {found}.")]
    Unsupported { found: String },
    #[error("The file appears to be damaged or incomplete.")]
    Truncated,
    #[error("This image is too large to open ({0}).")]
    TooLarge(String),
    /// Not a failure: another reader holds the one large decoded LZW strip.
    /// Try again later.
    #[error("Busy reading another large file.")]
    Busy,
    #[error(transparent)]
    Os(#[from] io::Error),
}

impl IoError {
    /// An I/O error met while reading at a place the file's own length says
    /// exists: running out of bytes there means the file is cut short.
    pub(crate) fn from_read(err: io::Error) -> Self {
        if err.kind() == io::ErrorKind::UnexpectedEof {
            IoError::Truncated
        } else {
            IoError::Os(err)
        }
    }

    /// An error from the `tiff` crate, in our own words.
    pub(crate) fn from_tiff(err: tiff::TiffError) -> Self {
        use tiff::TiffError;
        match err {
            TiffError::IoError(err) => IoError::from_read(err),
            TiffError::UnsupportedError(err) => IoError::Unsupported {
                found: err.to_string(),
            },
            TiffError::LimitsExceeded => IoError::TooLarge("a part of it is too big".to_string()),
            other => IoError::Read(other.to_string()),
        }
    }
}
