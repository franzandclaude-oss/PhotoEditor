//! Reading scans: TIFF structure, page roles, metadata and pixels.
//!
//! Sizes read from a file are untrusted. [`TiffSource::open`] checks every
//! dimension, count, offset and length against [`limits`] and the length of
//! the file before anything is allocated from them.

mod error;
pub mod limits;
mod silverfast;
mod tiff_read;

pub use error::IoError;
pub use silverfast::{SilverFastInfo, parse_silverfast_xmp};
pub use tiff_read::{
    Channels, Compression, LARGE_STRIP_BYTES, PageInfo, PageRole, SampleDepth, Samples, ScanMeta,
    StripPermit, TiffSource, large_strip_in_use, try_large_strip_permit,
};
