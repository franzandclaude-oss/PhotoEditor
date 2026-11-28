//! Helpers shared by the test binaries of this crate.

#![allow(dead_code)]

use pe_engine::{
    EngineError, Linearizer, Progress, Scan, ScanMemory, SourceFile, Tone, load_scan,
    scan_bytes_needed,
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

/// A tone that changes every pixel of a colour scan and keeps it colour:
/// balance, Levels (master and red), Curves and saturation with vibrance.
pub fn colour_tone() -> Tone {
    let mut tone = Tone::default();
    tone.balance.temperature = 25.0;
    tone.balance.tint = -10.0;
    tone.levels.master.in_black = 0.05;
    tone.levels.master.in_white = 0.92;
    tone.levels.master.gamma = 1.3;
    tone.levels.red.gamma = 0.9;
    tone.curves.master.points = vec![[0.0, 0.0], [0.25, 0.2], [0.75, 0.82], [1.0, 1.0]];
    tone.saturation.saturation = 25.0;
    tone.saturation.vibrance = 15.0;
    tone
}

/// Black-and-white with its own mix and nothing else: one channel on a
/// colour scan.
pub fn bw_tone() -> Tone {
    let mut tone = Tone::default();
    tone.bw.on = true;
    tone.bw.red = 40.0;
    tone.bw.green = 50.0;
    tone.bw.blue = 10.0;
    tone
}

/// Black-and-white, Levels and split toning: three channels on any scan
/// (on a grey scan the mix is ignored and the toning counts).
pub fn toned_tone() -> Tone {
    let mut tone = bw_tone();
    tone.levels.master.gamma = 1.2;
    tone.toning.on = true;
    tone.toning.split = true;
    tone.toning.highlights.hue = 35.0;
    tone.toning.highlights.strength = 45.0;
    tone.toning.shadows.hue = 210.0;
    tone.toning.shadows.strength = 35.0;
    tone.toning.balance = 10.0;
    tone
}
