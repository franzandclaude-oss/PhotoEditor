//! Opens one scan the way the app does and prints how long it took and how
//! much memory the process used at its peak.
//!
//! ```text
//! cargo run --release -p pe-engine --example open_bench -- <file> [--identity]
//! ```
//!
//! The reduced levels are averaged through the file's embedded profile when
//! it has one (as the app will), unless `--identity` is given.

use pe_color::IccProfile;
use pe_engine::{Linearizer, Progress, ScanMemory, SourceFile, load_scan, scan_bytes_needed};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

/// The ledger's budget on the 8 GB laptop.
const BUDGET: u64 = 2 << 30;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let identity = args.iter().any(|a| a == "--identity");
    let Some(file) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("usage: open_bench <file> [--identity]");
        return ExitCode::FAILURE;
    };
    match run(Path::new(file), identity) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{file}: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &Path, identity: bool) -> Result<(), String> {
    let text = |e: &dyn std::fmt::Display| e.to_string();
    let mb = |bytes: u64| bytes as f64 / 1e6;
    let start = Instant::now();

    let mut src = SourceFile::open(path).map_err(|e| text(&e))?;
    let opened = src.stamp().map_err(|e| text(&e))?;
    let header = src.header().map_err(|e| text(&e))?;
    let image = &header.image;
    let fingerprint = src
        .fingerprint(image.width, image.height)
        .map_err(|e| text(&e))?;
    let header_seconds = start.elapsed().as_secs_f64();

    let profile = header
        .meta
        .icc
        .as_deref()
        .and_then(|bytes| IccProfile::from_bytes(bytes).ok());
    let (lin, built_for) = match &profile {
        Some(profile) if !identity => (Linearizer::from_profile(profile), profile.hash()),
        _ => (Linearizer::identity(), 0),
    };

    let needed = scan_bytes_needed(&header).ok_or("the image is too large to count")?;
    let memory = ScanMemory::new(BUDGET);
    let grant = memory.reserve(needed).ok_or_else(|| {
        format!(
            "{:.0} MB is over the {:.0} MB budget",
            mb(needed),
            mb(BUDGET)
        )
    })?;
    let cancel = AtomicBool::new(false);
    let progress = Progress {
        report: &|_| {},
        cancel: &cancel,
    };
    let scan =
        load_scan(&mut src, opened, &lin, built_for, grant, &progress).map_err(|e| text(&e))?;
    let seconds = start.elapsed().as_secs_f64();

    println!("file          {}", path.display());
    println!(
        "image         {}×{} {:?} {:?} {:?}, {:.1} MB on disk",
        image.width,
        image.height,
        image.channels,
        image.depth,
        image.compression,
        mb(fingerprint.file_len)
    );
    println!(
        "pages         infrared: {}, levels: {}",
        if scan.ir.is_some() { "yes" } else { "no" },
        scan.level_count()
    );
    println!(
        "profile       {}",
        match &profile {
            Some(p) if lin.is_identity() =>
                format!("{} (linear: averaged directly)", p.description()),
            Some(p) => format!("{} (averaged through tables)", p.description()),
            None => "none embedded (averaged directly)".to_string(),
        }
    );
    println!("header        {header_seconds:.3} s (structure and fingerprint)");
    println!("load          {seconds:.3} s (open to all levels built)");
    println!(
        "ledger        {:.1} MB in whole-image buffers",
        mb(memory.used())
    );
    match peak_resident_bytes() {
        Some(peak) => println!("peak memory   {:.1} MB resident", mb(peak)),
        None => println!("peak memory   not available on this system"),
    }
    Ok(())
}

/// The most memory this process has had resident, in bytes.
#[cfg(unix)]
fn peak_resident_bytes() -> Option<u64> {
    // SAFETY: `getrusage` fills the struct it is given; zeroed is a valid
    // starting value for it.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut usage) != 0 {
            return None;
        }
        usage
    };
    let max = u64::try_from(usage.ru_maxrss).ok()?;
    // Bytes on macOS, kilobytes elsewhere.
    Some(if cfg!(target_os = "macos") {
        max
    } else {
        max * 1024
    })
}

/// The most memory this process has had resident (its peak working set), in
/// bytes.
#[cfg(windows)]
fn peak_resident_bytes() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the call fills the struct it is given, whose size it is told;
    // zeroed is a valid starting value for it.
    let counters = unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) == 0 {
            return None;
        }
        counters
    };
    Some(counters.PeakWorkingSetSize as u64)
}

#[cfg(not(any(unix, windows)))]
fn peak_resident_bytes() -> Option<u64> {
    None
}
