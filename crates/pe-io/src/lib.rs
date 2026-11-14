//! Reading scans: TIFF structure, page roles, metadata and pixels. Writing
//! JPEGs, and the details recorded in exported files.
//!
//! Sizes read from a file are untrusted. [`TiffSource::open`] checks every
//! dimension, count, offset and length against [`limits`] and the length of
//! the file before anything is allocated from them.

mod error;
mod jpeg_write;
pub mod limits;
mod meta;
mod silverfast;
mod tiff_read;
mod tiff_write;

pub use error::IoError;
pub use jpeg_write::{JpegWriteOpts, write_jpeg};
pub use meta::{ExportMeta, FilenameGuess, build_xmp, parse_filename};
pub use silverfast::{SilverFastInfo, parse_silverfast_xmp};
pub use tiff_read::{
    Channels, Compression, LARGE_STRIP_BYTES, PageInfo, PageRole, SampleDepth, Samples, ScanMeta,
    StripPermit, TiffSource, large_strip_in_use, try_large_strip_permit,
};
pub use tiff_write::{TiffWriteOpts, TiffWriter};
