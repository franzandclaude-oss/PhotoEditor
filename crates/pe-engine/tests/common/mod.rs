//! Helpers shared by the test binaries of this crate.

#![allow(dead_code)]

use pe_engine::{
    EngineError, Linearizer, Progress, Scan, ScanMemory, SourceFile, load_scan, scan_bytes_needed,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub const MIB: u64 = 1 << 20;

/// A progress report nobody reads.
pub const NO_REPORT: &(dyn Fn(f32) + Sync) = &|_| {};

pub fn progress(cancel: &AtomicBool) -> Progress<'_> {
    Progress {
        report: NO_REPORT,
        cancel,
    }
}

pub fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

/// The open sequence as a caller runs it: one handle, the stamp before
/// anything is read, the whole load granted up front.
pub fn load_with(
    path: &Path,
    mem: &Arc<ScanMemory>,
    lin: &Linearizer,
    built_for: u64,
    p: &Progress,
) -> Result<Scan, EngineError> {
    let mut src = SourceFile::open(path)?;
    let opened = src.stamp()?;
    let header = src.header()?;
    let needed = scan_bytes_needed(&header).unwrap();
    let grant = mem.reserve(needed).unwrap();
    load_scan(&mut src, opened, lin, built_for, grant, p)
}

pub fn load(path: &Path, mem: &Arc<ScanMemory>, lin: &Linearizer) -> Result<Scan, EngineError> {
    let cancel = AtomicBool::new(false);
    load_with(path, mem, lin, 0, &progress(&cancel))
}
