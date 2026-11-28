//! Opens one scan the way the app does and prints how long it took and how
//! much memory the process used at its peak; with `--export`, then exports
//! it as the "TIFF 16-bit (print / archive)" preset does and times that too.
//!
//! ```text
//! cargo run --release -p pe-engine --example open_bench -- <file> [--identity] [--export <out.tif>] [--tone]
//! ```
//!
//! The reduced levels are averaged through the file's embedded profile when
//! it has one (as the app will), unless `--identity` is given.
//!
//! The export holds level 0 alone, as the app's does, and writes 16-bit
//! LZW at the original size in the scan's own profile. With `--tone`, the
//! document has a tone (balance, Levels, a master curve, saturation and
//! vibrance: the samples test's colour tone, copied here because
//! `tests/common` can't be reached from an example), so the export runs
//! the tone stage (stage 2, Task 9).

use pe_color::IccProfile;
use pe_engine::{
    Destination, DestinationNow, EditDoc, ExportFormat, ExportSize, ExportSpec, InputProfileChoice,
    Linearizer, OutputProfile, Progress, Renderer, ScanMemory, SourceFile, TileCache, Tone,
    cache_budget, classify, destination_now, export, load_scan, scan_bytes_needed,
};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

/// The ledger's budget on the 8 GB laptop.
const BUDGET: u64 = 2 << 30;

fn main() -> ExitCode {
    let usage = "usage: open_bench <file> [--identity] [--export <out.tif>] [--tone]";
    let mut identity = false;
    let mut toned = false;
    let mut export_to = None;
    let mut file = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--identity" => identity = true,
            "--tone" => toned = true,
            "--export" => match args.next() {
                Some(out) => export_to = Some(PathBuf::from(out)),
                None => {
                    eprintln!("{usage}");
                    return ExitCode::FAILURE;
                }
            },
            _ if file.is_none() && !arg.starts_with("--") => file = Some(arg),
            _ => {
                eprintln!("{usage}");
                return ExitCode::FAILURE;
            }
        }
    }
    let Some(file) = file else {
        eprintln!("{usage}");
        return ExitCode::FAILURE;
    };
    match run(Path::new(&file), identity, toned, export_to.as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{file}: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &Path, identity: bool, toned: bool, export_to: Option<&Path>) -> Result<(), String> {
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
    let ledger_after_load = memory.used();

    // The export, from level 0 alone, with the document a first opening
    // starts with.
    let exported = match export_to {
        Some(dest) => {
            let doc = EditDoc {
                film: classify(&header.meta, image.channels, None),
                input_profile: InputProfileChoice::Auto,
                tone: if toned {
                    colour_tone()
                } else {
                    Tone::default()
                },
                ..EditDoc::default()
            };
            let spec = ExportSpec {
                format: ExportFormat::Tiff {
                    sixteen_bit: true,
                    lzw: true,
                },
                size: ExportSize::Original,
                profile: OutputProfile::Source,
            };
            let level0 = scan.level0_only();
            // The tile cache the 8 GB laptop is given.
            let cache = Arc::new(TileCache::new(cache_budget(8 << 30)));
            let renderer = Renderer::new(level0.clone(), cache);
            let begun = Instant::now();
            // An earlier run's export is replaced.
            let expected = match destination_now(dest, &level0) {
                DestinationNow::Present(stamp) => Destination::Confirmed(stamp),
                _ => Destination::Absent,
            };
            export(
                &renderer, &level0, &doc, &spec, None, dest, expected, &memory, &progress,
            )
            .map_err(|e| format!("export: {e}"))?;
            let size = std::fs::metadata(dest).map_err(|e| text(&e))?.len();
            Some((dest, begun.elapsed().as_secs_f64(), size))
        }
        None => None,
    };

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
    if let Some((dest, export_seconds, size)) = exported {
        println!(
            "export        {export_seconds:.3} s (16-bit LZW TIFF, original size{}) to {}, {:.1} MB",
            if toned { ", toned" } else { "" },
            dest.display(),
            mb(size)
        );
    }
    println!(
        "ledger        {:.1} MB in whole-image buffers",
        mb(ledger_after_load)
    );
    match peak_resident_bytes() {
        Some(peak) => println!("peak memory   {:.1} MB resident", mb(peak)),
        None => println!("peak memory   not available on this system"),
    }
    Ok(())
}

/// Balance, Levels, a master curve, saturation and vibrance.
fn colour_tone() -> Tone {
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
