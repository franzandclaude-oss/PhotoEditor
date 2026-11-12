//! The engine's foundations: pixel buffers at native depth, the pyramid of
//! reduced levels, loading a scan, its fingerprint, and the memory ledger
//! that every whole-image buffer in the process is counted by.
//!
//! No whole-image buffer is allocated before the ledger ([`ScanMemory`]) has
//! granted its bytes, and the bytes go back only when the buffer is dropped.
//! Buffers are shared (`Arc`), never copied, between the open photo, a
//! rebuild of the reduced levels and an export.

mod error;
mod fingerprint;
mod linearize;
mod memory;
mod pyramid;
mod raster;
mod scan;
mod source;

pub use error::EngineError;
pub use fingerprint::Fingerprint;
pub use linearize::Linearizer;
pub use memory::{Reservation, ScanMemory, scan_budget};
pub use pyramid::{Reduced, build_reduced, level_dims, reduced_bytes_needed, scan_bytes_needed};
pub use raster::{Raster, ch_of, channel_count};
pub use scan::{LoadHooks, Progress, Scan, load_scan, load_scan_hooked, peek_meta, quick_preview};
pub use source::{ScanHeader, SourceFile, SourceStamp, hash_source, hash_source_hooked};
