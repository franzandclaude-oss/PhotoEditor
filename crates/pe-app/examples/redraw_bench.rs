//! How fast a tone drag redraws, on the real path: the app's worker draws
//! the tiles and the viewer's own tile logic (`TileView`) paces them,
//! headlessly, with no GPU (plan, Task 9).
//!
//! ```text
//! cargo run --release -p pe-app --example redraw_bench -- <scan> [--levels-only] [--no-histogram] [--viewport WxH] [--seconds N] [--screen file.icc]
//! cargo run --release -p pe-app --example redraw_bench -- --raw <scan> [--open-raw] [--with-tone] [--split] [--levels-only] [--no-histogram] [--viewport WxH] [--seconds N] [--screen file.icc]
//! ```
//!
//! A 1920 × 1080 viewer at fit (or `--viewport`, in physical pixels), sRGB
//! screen (or `--screen`, a screen profile's file; the line "screen" says
//! whether the fast display path took it). The photo is opened as the
//! app opens it, given a tone, and drawn sharp. Then:
//!
//! 1. **The drag.** The master Levels gamma changes 60 times a second for
//!    5 seconds, through `PhotoState::edit` (the path a panel's drag takes).
//!    Frames are drawn 60 times a second, uploading at most 8 tiles each,
//!    as the window does. Each change also builds a tone stage on its own
//!    (A11), and each edit drawn is followed by the histogram (Task 10,
//!    `Renderer::histograms` at the fit level, with the Levels graph of
//!    what goes into Levels): one pass over that level's working tiles
//!    through the stage, on a thread of its own, the latest waiting one
//!    replacing an older, as the worker schedules it. Prints
//!    the edits drawn a second (every visible tile drawn), how many were
//!    drawn at the coarser level, and the median time from an edit's start
//!    to its being drawn.
//! 2. **Single redraws.** Fifteen tone changes, each drawn whole before
//!    the next, with frames as fast as they come (so the time is the
//!    worker's): the median full redraw, toned and with no tone. The
//!    difference is the tone stage's share. The stage is also timed on its
//!    own over the same pixels on one core.
//! 3. **The stage build:** the median and longest `ToneStage::new` over
//!    the drag's changes.
//!
//! The tone is balance, Levels, a master curve, saturation and vibrance
//! (the samples test's colour tone; `tests/common` can't be reached from
//! an example, so its numbers are copied here). `--levels-only` uses
//! master Levels alone, which is what Task 11's first panel drags.
//! `--no-histogram` leaves the histogram out, to see what it
//! costs the drag.
//!
//! # Raw negatives (`--raw <scan>`, stage 3 Task 9)
//!
//! The photo is opened through a `Session`, as the app opens it, so Auto is
//! asked in the session's own order (the bench pumps the session every
//! frame and draws frames at the window's pace). The scan is linked into a
//! temporary folder first (a hard link, a symbolic link or a copy), so the
//! autosave's sidecar never lands beside your scan.
//!
//! 1. **Open to sharp.** From the open to the first frame with every
//!    visible tile drawn at the fit level *with the conversion set* (the
//!    reduced level, Auto, the plan and the sharp tiles all included; it is
//!    `--debug`'s `SharpTimer`, which counts only such frames). Printed as
//!    the time the photo appeared, the time Auto finished, and the time it
//!    was sharp. `--open-raw` stops here (no drags).
//! 2. **Three conversion drags**, each `--seconds` long, sent as a panel
//!    sends them (`StartDrag`, an `EditDrag` a frame, `EndDrag`): the
//!    exposure from −3 to 3 over 100 steps and back, the contrast −60 to 60,
//!    and the red channel's black point (`shadow_balance[0]`) −100 to 100.
//!    Each prints what the tone drag prints, and the plan's build time per
//!    step (`Develop::build`: median and longest).
//!    `--with-tone` puts the tone of the tone bench on top of the conversion
//!    first; `--split` runs the drags with the split view's before stream in
//!    use.
//! 3. **Peak memory**: the process's resident memory, *sampled* every 20 ms
//!    on a thread of its own (so a peak between two samples is missed), after
//!    the open and at the end.
//!
//! `make_raw` writes generated scans to try it on.

use pe_app::before_after::BeforeUse;
use pe_app::debug::{SharpTimer, shows_conversion};
use pe_app::dirs::AppDirs;
use pe_app::disk_writer::DiskWriter;
use pe_app::photo_state::DiskStore;
use pe_app::save_queue::SaveQueue;
use pe_app::session::{Action, Session};
use pe_app::test_support::NoTextures;
use pe_app::view::pacing::{DrawKey, FrameInput, FrameOutcome, TileView};
use pe_app::view::transform::ViewTransform;
use pe_app::view::viewer::visible_tiles;
use pe_app::worker::{Done, Job, LoadedPhoto, Worker};
use pe_color::IccProfile;
use pe_engine::{
    Develop, EditDoc, Renderer, ScanMemory, ScreenPath, TileCache, TileId, Tone, ToneStage,
    cache_budget, level_for, scan_budget,
};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// The window's limit (viewer.rs).
const UPLOADS_PER_FRAME: usize = 8;
const FRAME: Duration = Duration::from_micros(16_667);

fn main() -> ExitCode {
    let usage = "usage: redraw_bench <scan> [--levels-only] [--no-histogram] [--viewport WxH] [--seconds N] [--screen file.icc]\n       redraw_bench --raw <scan> [--open-raw] [--with-tone] [--split] [--levels-only] [--no-histogram] [--viewport WxH] [--seconds N] [--screen file.icc]";
    let mut raw = false;
    let mut open_only = false;
    let mut with_tone = false;
    let mut split = false;
    let mut screen = None;
    let mut viewport = [1920.0f32, 1080.0];
    let mut levels_only = false;
    let mut with_histogram = true;
    let mut seconds = 5u64;
    let mut file = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--levels-only" => levels_only = true,
            "--no-histogram" => with_histogram = false,
            "--raw" => raw = true,
            "--open-raw" => open_only = true,
            "--with-tone" => with_tone = true,
            "--split" => split = true,
            "--viewport" => {
                let size = args.next().and_then(|v| {
                    let (w, h) = v.split_once(['x', 'X'])?;
                    Some([w.parse::<u32>().ok()?, h.parse::<u32>().ok()?])
                });
                match size {
                    Some([w, h]) if w > 0 && h > 0 => viewport = [w as f32, h as f32],
                    _ => {
                        eprintln!("{usage}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--screen" => match args.next() {
                Some(file) => screen = Some(PathBuf::from(file)),
                None => {
                    eprintln!("{usage}");
                    return ExitCode::FAILURE;
                }
            },
            "--seconds" => match args.next().and_then(|s| s.parse().ok()) {
                Some(n) if n > 0 => seconds = n,
                _ => {
                    eprintln!("{usage}");
                    return ExitCode::FAILURE;
                }
            },
            _ if file.is_none() && !arg.starts_with("--") => file = Some(PathBuf::from(arg)),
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
    if (open_only || with_tone || split) && !raw {
        eprintln!("--open-raw, --with-tone and --split go with --raw\n{usage}");
        return ExitCode::FAILURE;
    }
    let result = if raw {
        run_raw(
            &file,
            &RawOptions {
                viewport,
                levels_only,
                with_histogram,
                seconds,
                screen: screen.as_deref(),
                open_only,
                with_tone,
                split,
            },
        )
    } else {
        run(
            &file,
            viewport,
            levels_only,
            with_histogram,
            seconds,
            screen.as_deref(),
        )
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{}: {message}", file.display());
            ExitCode::FAILURE
        }
    }
}

/// The tone the drag starts from.
fn base_tone(levels_only: bool) -> Tone {
    let mut tone = Tone::default();
    tone.levels.master.in_black = 0.05;
    tone.levels.master.in_white = 0.92;
    tone.levels.master.gamma = 1.3;
    if !levels_only {
        tone.balance.temperature = 25.0;
        tone.balance.tint = -10.0;
        tone.levels.red.gamma = 0.9;
        tone.curves.master.points = vec![[0.0, 0.0], [0.25, 0.2], [0.75, 0.82], [1.0, 1.0]];
        tone.saturation.saturation = 25.0;
        tone.saturation.vibrance = 15.0;
    }
    tone
}

/// The computer's memory, as the app reads it.
fn total_ram() -> u64 {
    use sysinfo::{MemoryRefreshKind, RefreshKind, System};
    System::new_with_specifics(
        RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
    )
    .map(|system| system.total_memory())
    .ok()
    .filter(|&bytes| bytes > 0)
    .unwrap_or(8 << 30)
}

fn open(worker: &Worker, path: &Path) -> Result<LoadedPhoto, String> {
    worker.submit(Job::Load {
        token: 1,
        path: path.to_path_buf(),
        unsaved: None,
    });
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        for done in worker.poll() {
            if let Done::Loaded { result, .. } = done {
                return result.map(|photo| *photo);
            }
        }
        if Instant::now() > deadline {
            return Err("the load took over two minutes".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// The view at fit, and the level and tiles it shows.
struct Fit {
    viewport: [f32; 2],
    t: ViewTransform,
    level: u8,
    levels: u8,
    ids: Vec<TileId>,
}

impl Fit {
    fn of(photo: &LoadedPhoto, viewport: [f32; 2]) -> Self {
        Self::new(
            &photo.renderer,
            photo.scan.level_count(),
            photo.state.doc(),
            viewport,
        )
    }

    fn new(renderer: &Renderer, levels: u8, doc: &EditDoc, viewport: [f32; 2]) -> Self {
        let (w, h) = renderer.output_size(doc, 0);
        let t = ViewTransform::fit([w, h], viewport);
        let level = level_for(t.zoom, levels);
        let ids = visible_tiles(renderer, doc, &t, viewport, level);
        Fit {
            viewport,
            t,
            level,
            levels,
            ids,
        }
    }
}

/// The viewer's tile logic on the real worker.
struct Viewing<'a> {
    view: TileView<NoTextures>,
    renderer: Arc<Renderer>,
    /// The photo's opening (the draw key's photo).
    photo: u64,
    /// The before stream's use: `Shown` for the split view.
    before: BeforeUse,
    fit: &'a Fit,
    display: IccProfile,
}

impl Viewing<'_> {
    fn frame(&mut self, worker: &Worker, doc: &Arc<EditDoc>, now: Instant) -> FrameOutcome {
        let renderer = &self.renderer;
        let fit = self.fit;
        let visible = |level: u8| visible_tiles(renderer, doc, &fit.t, fit.viewport, level);
        self.view.frame(
            &FrameInput {
                now,
                key: DrawKey {
                    photo: self.photo,
                    version: 0,
                    display: self.display.hash(),
                    linear: fit.t.zoom < 1.0,
                    clipping: false,
                },
                doc,
                renderer: Arc::downgrade(renderer),
                display: &self.display,
                new_layout: false,
                moved: false,
                level: fit.level,
                levels: fit.levels,
                visible: &visible,
                uploads: UPLOADS_PER_FRAME,
                before: self.before,
            },
            worker,
            &mut NoTextures,
        )
    }

    /// Draws `doc` whole, with frames as fast as they come; returns how
    /// long it took from its start.
    fn redraw(&mut self, worker: &Worker, doc: &Arc<EditDoc>) -> Result<Duration, String> {
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut generation = None;
        loop {
            let outcome = self.frame(worker, doc, Instant::now());
            if let Some(started) = outcome.started.last() {
                generation = Some(started.generation);
            }
            if let Some(resolved) = outcome.resolved
                && Some(resolved.generation) == generation
            {
                if resolved.failed {
                    return Err("a tile couldn't be drawn".into());
                }
                return Ok(resolved.took);
            }
            if Instant::now() > deadline {
                return Err("a redraw took over a minute".into());
            }
            thread::sleep(Duration::from_micros(250));
        }
    }
}

/// Task 10's histogram (`Renderer::histograms` at the fit level: the
/// picture and what goes into Levels), scheduled as the worker does it:
/// one at a time, on its own thread, the latest waiting request replacing
/// an older one.
struct Histograms {
    slot: Mutex<(Option<Arc<EditDoc>>, bool)>,
    wake: Condvar,
    made: Mutex<(u64, Duration)>,
}

impl Histograms {
    fn ask(&self, doc: &Arc<EditDoc>) {
        lock(&self.slot).0 = Some(Arc::clone(doc));
        self.wake.notify_all();
    }

    fn stop(&self) {
        lock(&self.slot).1 = true;
        self.wake.notify_all();
    }

    fn run(&self, renderer: &Renderer, level: u8) {
        loop {
            let doc = {
                let mut slot = lock(&self.slot);
                loop {
                    if slot.1 {
                        return;
                    }
                    if let Some(doc) = slot.0.take() {
                        break doc;
                    }
                    slot = self.wake.wait(slot).unwrap_or_else(PoisonError::into_inner);
                }
            };
            let begun = Instant::now();
            let made = renderer.histograms(&doc, level);
            std::hint::black_box(made.ok());
            let mut made = lock(&self.made);
            made.0 += 1;
            made.1 += begun.elapsed();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn median(mut values: Vec<Duration>) -> Duration {
    if values.is_empty() {
        return Duration::ZERO;
    }
    values.sort();
    values[values.len() / 2]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn run(
    path: &Path,
    viewport: [f32; 2],
    levels_only: bool,
    with_histogram: bool,
    seconds: u64,
    screen: Option<&Path>,
) -> Result<(), String> {
    let display = load_display(screen)?;
    let ram = total_ram();
    let home = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dirs = dirs_in(home.path());
    let worker = Worker::new(
        Arc::new(TileCache::new(cache_budget(ram))),
        ScanMemory::new(scan_budget(ram)),
        Arc::new(DiskStore),
        dirs,
        || {},
    );
    let begun = Instant::now();
    let mut photo = open(&worker, path)?;
    let opened = begun.elapsed();
    let fit = Fit::of(&photo, viewport);
    let channels = photo.renderer.channels();
    let (w, h) = photo.renderer.output_size(photo.state.doc(), 0);
    let (lw, lh) = photo.renderer.output_size(photo.state.doc(), fit.level);
    let pixels: u64 = fit
        .ids
        .iter()
        .map(|id| {
            let tw = 512.min(lw - id.tx * 512);
            let th = 512.min(lh - id.ty * 512);
            u64::from(tw) * u64::from(th)
        })
        .sum();
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    println!("file          {}", path.display());
    println!(
        "image         {w}×{h}, {channels} channel(s), opened in {:.2} s",
        opened.as_secs_f64()
    );
    println!(
        "fit view      {}×{} at {:.1}%: level {} of {} ({lw}×{lh}), {} tiles, {:.2} Mpx",
        viewport[0],
        viewport[1],
        fit.t.zoom * 100.0,
        fit.level,
        fit.levels,
        fit.ids.len(),
        pixels as f64 / 1e6
    );
    println!(
        "cores         {cores} ({} drawing tiles)",
        cores.saturating_sub(1).max(1)
    );
    println!(
        "tone          {}",
        match levels_only {
            true => "master Levels alone (the gamma dragged)",
            false =>
                "balance, Levels, a master curve, saturation and vibrance (the master gamma dragged)",
        }
    );

    let mut viewing = Viewing {
        view: TileView::new(1 << 30),
        renderer: Arc::clone(&photo.renderer),
        photo: 1,
        before: BeforeUse::Off,
        fit: &fit,
        display: display.clone(),
    };
    // Drawn once with no tone (so the working tiles are made and cached,
    // as for a photo already on screen), then with the tone.
    viewing.redraw(&worker, &Arc::clone(photo.state.doc()))?;
    let base = base_tone(levels_only);
    let toned = {
        let mut doc = (**photo.state.doc()).clone();
        doc.tone = base.clone();
        Arc::new(doc)
    };
    viewing.redraw(&worker, &toned)?;
    println!(
        "screen        {}: {}",
        display.description(),
        match worker.screen_path() {
            Some(ScreenPath::Fast) => "fast display on".to_string(),
            Some(ScreenPath::Refused(why)) => format!("FAST DISPLAY OFF: {why}"),
            Some(ScreenPath::SwitchedOff) => "fast display switched off".to_string(),
            None => "not known".to_string(),
        }
    );
    thread::sleep(Duration::from_millis(300));

    // 2. Single redraws, toned and with no tone. (Before the drag, so the
    // drag's histograms don't run beside them.)
    let gamma_at = |i: usize| 1.3 + 0.4 * ((i as f32) * 0.37).sin();
    let mut toned_times = Vec::new();
    let mut plain_times = Vec::new();
    let plain = Arc::new({
        let mut doc = (**photo.state.doc()).clone();
        doc.tone = Tone::default();
        doc
    });
    for i in 0..15 {
        let mut doc = (*toned).clone();
        doc.tone.levels.master.gamma = gamma_at(i);
        toned_times.push(viewing.redraw(&worker, &Arc::new(doc))?);
        thread::sleep(Duration::from_millis(200));
        // The same document again, as a new one: every tile is drawn again
        // from the cached working tiles, with no tone.
        plain_times.push(viewing.redraw(&worker, &Arc::new((*plain).clone()))?);
        thread::sleep(Duration::from_millis(200));
    }
    let (toned_redraw, plain_redraw) = (median(toned_times), median(plain_times));

    // The stage alone over the same pixels, on one core.
    // Through the develop the app draws with (one path, decision 201), so
    // a trimmed photo is measured as the app draws it.
    let develop = photo.renderer.develop(&toned);
    if !develop.has_tone() {
        return Err("the tone is identity".into());
    }
    let mut stage_best = Duration::MAX;
    for _ in 0..3 {
        let begun = Instant::now();
        for id in &fit.ids {
            let tile = photo
                .renderer
                .working_tile(&toned, *id)
                .map_err(|e| e.to_string())?;
            let out_ch = usize::from(develop.out_channels());
            let mut out = vec![0.0f32; tile.len() / usize::from(channels) * out_ch];
            develop.apply(&tile, &mut out);
            std::hint::black_box(&out);
        }
        stage_best = stage_best.min(begun.elapsed());
    }

    // 1. The drag.
    photo.state.edit(|doc| doc.tone = base.clone());
    let histograms = Arc::new(Histograms {
        slot: Mutex::new((None, false)),
        wake: Condvar::new(),
        made: Mutex::new((0, Duration::ZERO)),
    });
    let mut builds = Vec::new();
    let mut drawn = 0usize;
    let mut failed = 0usize;
    let mut coarse = 0usize;
    let mut fine_took = Vec::new();
    let mut coarse_took = Vec::new();
    let mut coarse_gens = std::collections::HashSet::new();
    let mut edit_gens = std::collections::HashSet::new();
    let drag = Duration::from_secs(seconds);
    let renderer = Arc::clone(&photo.renderer);
    thread::scope(|scope| -> Result<(), String> {
        let for_histograms = Arc::clone(&histograms);
        let level = fit.level;
        scope.spawn(move || for_histograms.run(&renderer, level));
        let begun = Instant::now();
        let mut next = begun;
        let mut step = 0usize;
        while begun.elapsed() < drag {
            step += 1;
            let gamma = 1.3 + 0.6 * ((step as f32) * 0.05).sin();
            photo.state.edit(|doc| doc.tone.levels.master.gamma = gamma);
            let doc = Arc::clone(photo.state.doc());
            let built = Instant::now();
            std::hint::black_box(ToneStage::new(&doc.tone, channels));
            builds.push(built.elapsed());
            let outcome = viewing.frame(&worker, &doc, Instant::now());
            for started in &outcome.started {
                if started.edit {
                    edit_gens.insert(started.generation);
                }
                if started.level > fit.level {
                    coarse_gens.insert(started.generation);
                }
            }
            if let Some(resolved) = outcome.resolved
                && edit_gens.contains(&resolved.generation)
            {
                let is_coarse = coarse_gens.contains(&resolved.generation);
                match (resolved.failed, is_coarse) {
                    (true, _) => failed += 1,
                    (false, true) => {
                        coarse += 1;
                        coarse_took.push(resolved.took);
                    }
                    (false, false) => fine_took.push(resolved.took),
                }
                if !resolved.failed {
                    drawn += 1;
                    if with_histogram {
                        histograms.ask(&doc);
                    }
                }
            }
            next += FRAME;
            thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        histograms.stop();
        Ok(())
    })?;
    let (made, histogram_time) = *lock(&histograms.made);

    let per_second = drawn as f64 / drag.as_secs_f64();
    println!();
    println!(
        "drag          {per_second:.1} edits drawn a second ({drawn} in {seconds} s; {coarse} of them at the coarser level; {failed} with a part missing)"
    );
    println!(
        "              median edit to drawn: {:.1} ms sharp ({} edits), {:.1} ms coarser ({} edits)",
        ms(median(fine_took.clone())),
        fine_took.len(),
        ms(median(coarse_took.clone())),
        coarse_took.len()
    );
    println!(
        "              histogram{}: {made} made, {:.1} ms each",
        if with_histogram { "" } else { " (left out)" },
        if made == 0 {
            0.0
        } else {
            ms(histogram_time) / made as f64
        }
    );
    println!(
        "full redraw   median {:.1} ms toned, {:.1} ms with no tone: the stage's share {:.0}%",
        ms(toned_redraw),
        ms(plain_redraw),
        100.0 * (1.0 - plain_redraw.as_secs_f64() / toned_redraw.as_secs_f64())
    );
    println!(
        "stage alone   {:.1} ms on one core over the fit view's {:.2} Mpx ({:.0} ns/px)",
        ms(stage_best),
        pixels as f64 / 1e6,
        stage_best.as_secs_f64() * 1e9 / pixels as f64
    );
    println!(
        "stage build   median {:.1} µs, longest {:.1} µs ({} builds)",
        median(builds.clone()).as_secs_f64() * 1e6,
        builds
            .iter()
            .max()
            .copied()
            .unwrap_or_default()
            .as_secs_f64()
            * 1e6,
        builds.len()
    );
    Ok(())
}

fn load_display(screen: Option<&Path>) -> Result<IccProfile, String> {
    match screen {
        None => Ok(IccProfile::srgb()),
        Some(file) => {
            let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
            IccProfile::from_bytes(&bytes).map_err(|e| format!("{}: {e}", file.display()))
        }
    }
}

fn dirs_in(home: &Path) -> AppDirs {
    AppDirs {
        config: home.join("config"),
        cache: home.join("cache"),
        data: home.join("data"),
        documents: home.join("documents"),
    }
}

// ------------------------------------------------------------ raw negatives

/// One step of a drag: the document's change at step `n`.
type SetStep = fn(&mut EditDoc, usize);

struct RawOptions<'a> {
    viewport: [f32; 2],
    levels_only: bool,
    with_histogram: bool,
    seconds: u64,
    screen: Option<&'a Path>,
    open_only: bool,
    with_tone: bool,
    split: bool,
}

/// The process's resident memory, sampled on a thread of its own every
/// 20 ms; the largest sample is the peak. A peak shorter than that can be
/// missed, so it is reported as sampled.
struct PeakMemory {
    peak: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl PeakMemory {
    fn start() -> Self {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, get_current_pid};
        let peak = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (for_thread, stop_thread) = (Arc::clone(&peak), Arc::clone(&stop));
        let thread = thread::spawn(move || {
            let (Ok(pid), Ok(mut system)) = (
                get_current_pid(),
                System::new_with_specifics(sysinfo::RefreshKind::nothing()),
            ) else {
                return;
            };
            let kind = ProcessRefreshKind::nothing().with_memory();
            while !stop_thread.load(Ordering::Relaxed) {
                system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, kind);
                if let Some(process) = system.process(pid) {
                    for_thread.fetch_max(process.memory(), Ordering::Relaxed);
                }
                thread::sleep(Duration::from_millis(20));
            }
        });
        PeakMemory {
            peak,
            stop,
            thread: Some(thread),
        }
    }

    fn mb(&self) -> f64 {
        self.peak.load(Ordering::Relaxed) as f64 / 1e6
    }
}

impl Drop for PeakMemory {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// `scan` seen from a new folder, so that the autosave's sidecar is written
/// there: a hard link, else a symbolic link, else a copy.
fn link_scan(scan: &Path, folder: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let name = scan.file_name().ok_or("the scan has no name")?;
    let source = std::path::absolute(scan).map_err(|e| e.to_string())?;
    let dest = folder.join(name);
    if std::fs::hard_link(&source, &dest).is_ok() {
        return Ok(dest);
    }
    #[cfg(unix)]
    if std::os::unix::fs::symlink(&source, &dest).is_ok() {
        return Ok(dest);
    }
    std::fs::copy(&source, &dest).map_err(|e| format!("{}: {e}", source.display()))?;
    Ok(dest)
}

/// What the session shows now: the open photo's document, renderer and
/// opening, and whether Auto is still working.
fn live(session: &Session) -> Option<(Arc<EditDoc>, Arc<Renderer>, u64, bool)> {
    let view = session.view();
    let photo = view.photo?;
    Some((
        Arc::clone(photo.state.doc()),
        Arc::clone(photo.renderer),
        photo.generation,
        photo.working.is_some(),
    ))
}

/// A frame of the window's pace: the session is pumped, as the app does.
fn tick(session: &mut Session, next: &mut Instant) {
    session.pump(Instant::now());
    *next += FRAME;
    thread::sleep(next.saturating_duration_since(Instant::now()));
}

/// 0 to 1 and back to 0, over `2 × period` steps.
fn triangle(step: usize, period: usize) -> f32 {
    let at = step % (2 * period);
    let up = if at < period { at } else { 2 * period - at };
    up as f32 / period as f32
}

fn lerp(low: f32, high: f32, t: f32) -> f32 {
    low + (high - low) * t
}

fn run_raw(path: &Path, o: &RawOptions) -> Result<(), String> {
    let display = load_display(o.screen)?;
    let ram = total_ram();
    let home = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dirs = dirs_in(home.path());
    let scan = link_scan(path, &home.path().join("scans"))?;
    let memory = PeakMemory::start();
    // The app's own pieces, as `PhotoEditorApp::new` makes them.
    let cache = Arc::new(TileCache::new(cache_budget(ram)));
    let mem = ScanMemory::new(scan_budget(ram));
    let worker = Worker::new(
        Arc::clone(&cache),
        Arc::clone(&mem),
        Arc::new(DiskStore),
        dirs.clone(),
        || {},
    );
    let queue = SaveQueue::new(DiskWriter::new(), || {});
    let mut session = Session::new(worker, queue, cache, mem, dirs);

    // 1. Open to sharp, through the session.
    let begun = Instant::now();
    let mut timer = SharpTimer::default();
    timer.opened(scan.clone(), begun, None);
    session.act(Action::Open(scan.clone()), begun);
    let deadline = begun + Duration::from_secs(900);
    let mut next = begun;
    let mut appeared = None;
    let ready = loop {
        if let Some((doc, renderer, generation, working)) = live(&session) {
            appeared.get_or_insert_with(|| begun.elapsed());
            if shows_conversion(&doc, working) {
                break (doc, renderer, generation, begun.elapsed());
            }
        }
        if Instant::now() > deadline {
            return Err("the photo wasn't ready (converted) within 15 minutes".into());
        }
        tick(&mut session, &mut next);
    };
    let (doc, renderer, mut generation, worked_out) = ready;
    if doc.conversion.is_none() {
        return Err("not a raw negative: there is no conversion to drag".into());
    }
    let levels = session
        .view()
        .photo
        .map(|p| p.scan.level_count())
        .ok_or("the photo closed")?;
    let fit = Fit::new(&renderer, levels, &doc, o.viewport);
    let channels = renderer.channels();
    let mut viewing = Viewing {
        view: TileView::new(1 << 30),
        renderer: Arc::clone(&renderer),
        photo: generation,
        before: BeforeUse::Off,
        fit: &fit,
        display: display.clone(),
    };
    let sharp_at = loop {
        let now = Instant::now();
        if let Some((doc, renderer, g, working)) = live(&session) {
            generation = g;
            viewing.photo = g;
            viewing.renderer = renderer;
            let outcome = viewing.frame(session.worker(), &doc, now);
            if outcome.resolved.is_some_and(|r| r.failed) {
                return Err("a tile couldn't be drawn".into());
            }
            let converted = shows_conversion(&doc, working);
            timer.frame(
                now,
                Some((scan.as_path(), generation)),
                viewing.view.sharp(),
                converted,
            );
            if let Some((_, took)) = timer.last() {
                break took;
            }
        }
        if now > deadline {
            return Err("the photo wasn't sharp within 15 minutes".into());
        }
        tick(&mut session, &mut next);
    };
    let (w, h) = renderer.output_size(&doc, 0);
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    println!("file          {}", path.display());
    println!(
        "image         {w}×{h}, {channels} channel(s), {cores} cores ({} drawing tiles)",
        cores.saturating_sub(1).max(1)
    );
    println!(
        "fit view      {}×{} at {:.1}%: level {} of {}, {} tiles",
        o.viewport[0],
        o.viewport[1],
        fit.t.zoom * 100.0,
        fit.level,
        fit.levels,
        fit.ids.len()
    );
    println!(
        "open to sharp {:.2} s: photo on screen at {:.2} s, Auto done at {:.2} s, sharp with the conversion at {:.2} s",
        sharp_at.as_secs_f64(),
        appeared.unwrap_or_default().as_secs_f64(),
        worked_out.as_secs_f64(),
        sharp_at.as_secs_f64(),
    );
    println!(
        "peak memory   {:.0} MB after the open (sampled)",
        memory.mb()
    );
    if o.open_only {
        return Ok(());
    }

    // 2. The conversion drags.
    let base = o.with_tone.then(|| base_tone(o.levels_only));
    println!(
        "tone          {}",
        match (&base, o.levels_only) {
            (None, _) => "none (the conversion alone)",
            (Some(_), true) => "master Levels alone, on top of the conversion",
            (Some(_), false) => "balance, Levels, a master curve, saturation and vibrance, on top",
        }
    );
    println!("split view    {}", if o.split { "open" } else { "closed" });
    if let Some(tone) = base {
        session.act(
            Action::Edit(Box::new(move |doc: &mut EditDoc| doc.tone = tone)),
            Instant::now(),
        );
    }
    if o.split {
        viewing.before = BeforeUse::Shown;
    }
    let drags: [(&str, SetStep); 3] = [
        ("exposure −3 → 3 over 100 steps", |doc, step| {
            if let Some(c) = &mut doc.conversion {
                c.exposure = lerp(-3.0, 3.0, triangle(step, 100));
            }
        }),
        ("contrast −60 ↔ 60", |doc, step| {
            if let Some(c) = &mut doc.conversion {
                c.contrast = lerp(-60.0, 60.0, triangle(step, 100));
            }
        }),
        (
            "red black point (shadow balance) −100 ↔ 100",
            |doc, step| {
                if let Some(c) = &mut doc.conversion {
                    c.shadow_balance[0] = lerp(-100.0, 100.0, triangle(step, 100));
                }
            },
        ),
    ];
    for (name, set) in drags {
        conversion_drag(name, set, &mut session, &mut viewing, o, channels)?;
    }
    println!(
        "peak memory   {:.0} MB at the end (sampled every 20 ms)",
        memory.mb()
    );
    Ok(())
}

/// One drag through the session, the way a panel sends it, drawn at the
/// window's pace; prints what the tone drag prints, and the plan's build
/// time per step.
fn conversion_drag(
    name: &str,
    set: SetStep,
    session: &mut Session,
    viewing: &mut Viewing<'_>,
    o: &RawOptions,
    channels: u8,
) -> Result<(), String> {
    // Drawn whole first, so the working tiles are made, as for a photo on
    // screen.
    let (start, _, _, _) = live(session).ok_or("the photo closed")?;
    // (As a new document, so that it is drawn again even if it was drawn
    // just before.)
    viewing.redraw(session.worker(), &Arc::new((*start).clone()))?;
    thread::sleep(Duration::from_millis(300));
    let fit_level = viewing.fit.level;
    let token = session.drag_token().ok_or("no drag can start")?;
    session.act(Action::StartDrag(token), Instant::now());
    let histograms = Arc::new(Histograms {
        slot: Mutex::new((None, false)),
        wake: Condvar::new(),
        made: Mutex::new((0, Duration::ZERO)),
    });
    let mut builds = Vec::new();
    let mut drawn = 0usize;
    let mut failed = 0usize;
    let mut coarse = 0usize;
    let mut fine_took = Vec::new();
    let mut coarse_took = Vec::new();
    let mut coarse_gens = std::collections::HashSet::new();
    let mut edit_gens = std::collections::HashSet::new();
    let drag = Duration::from_secs(o.seconds);
    let renderer = Arc::clone(&viewing.renderer);
    thread::scope(|scope| -> Result<(), String> {
        let for_histograms = Arc::clone(&histograms);
        scope.spawn(move || for_histograms.run(&renderer, fit_level));
        let begun = Instant::now();
        let mut next = begun;
        let mut step = 0usize;
        while begun.elapsed() < drag {
            step += 1;
            session.act(
                Action::EditDrag {
                    token,
                    tag: "bench",
                    edit: Box::new(move |doc: &mut EditDoc| set(doc, step)),
                },
                Instant::now(),
            );
            session.pump(Instant::now());
            let Some((doc, renderer, generation, _)) = live(session) else {
                histograms.stop();
                return Err("the photo closed".into());
            };
            viewing.photo = generation;
            viewing.renderer = renderer;
            let built = Instant::now();
            std::hint::black_box(Develop::build(&doc, channels));
            builds.push(built.elapsed());
            let outcome = viewing.frame(session.worker(), &doc, Instant::now());
            for started in &outcome.started {
                if started.edit {
                    edit_gens.insert(started.generation);
                }
                if started.level > fit_level {
                    coarse_gens.insert(started.generation);
                }
            }
            if let Some(resolved) = outcome.resolved
                && edit_gens.contains(&resolved.generation)
            {
                let is_coarse = coarse_gens.contains(&resolved.generation);
                match (resolved.failed, is_coarse) {
                    (true, _) => failed += 1,
                    (false, true) => {
                        coarse += 1;
                        coarse_took.push(resolved.took);
                    }
                    (false, false) => fine_took.push(resolved.took),
                }
                if !resolved.failed {
                    drawn += 1;
                    if o.with_histogram {
                        histograms.ask(&doc);
                    }
                }
            }
            next += FRAME;
            thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        histograms.stop();
        Ok(())
    })?;
    session.act(Action::EndDrag(token), Instant::now());
    // Back to where it began, drawn whole, for the next drag.
    session.act(
        Action::Edit(Box::new(move |doc: &mut EditDoc| {
            doc.conversion = start.conversion.clone();
        })),
        Instant::now(),
    );
    let (made, histogram_time) = *lock(&histograms.made);
    println!();
    println!("drag          {name}");
    println!(
        "              {:.1} edits drawn a second ({drawn} in {} s; {coarse} of them at the coarser level; {failed} with a part missing)",
        drawn as f64 / drag.as_secs_f64(),
        o.seconds
    );
    println!(
        "              median edit to drawn: {:.1} ms sharp ({} edits), {:.1} ms coarser ({} edits)",
        ms(median(fine_took.clone())),
        fine_took.len(),
        ms(median(coarse_took.clone())),
        coarse_took.len()
    );
    println!(
        "              histogram{}: {made} made, {:.1} ms each",
        if o.with_histogram { "" } else { " (left out)" },
        if made == 0 {
            0.0
        } else {
            ms(histogram_time) / made as f64
        }
    );
    println!(
        "              plan build: median {:.1} µs, longest {:.1} µs ({} builds)",
        median(builds.clone()).as_secs_f64() * 1e6,
        builds
            .iter()
            .max()
            .copied()
            .unwrap_or_default()
            .as_secs_f64()
            * 1e6,
        builds.len()
    );
    Ok(())
}
