//! How fast a tone drag redraws, on the real path: the app's worker draws
//! the tiles and the viewer's own tile logic (`TileView`) paces them,
//! headlessly, with no GPU (plan, Task 9).
//!
//! ```text
//! cargo run --release -p pe-app --example redraw_bench -- <scan> [--levels-only] [--no-histogram] [--viewport WxH] [--seconds N] [--screen file.icc]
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
//!    (A11), and each edit drawn is followed by a stand-in for the
//!    histogram (Task 10): one pass over the same level's working tiles
//!    through the stage, on a thread of its own, the latest waiting one
//!    replacing an older. Prints the edits drawn a second (every visible
//!    tile drawn), how many were drawn at the coarser level, and the
//!    median time from an edit's start to its being drawn.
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
//! `--no-histogram` leaves the histogram stand-in out, to see what it
//! costs the drag.

use pe_app::dirs::AppDirs;
use pe_app::photo_state::DiskStore;
use pe_app::test_support::NoTextures;
use pe_app::view::pacing::{DrawKey, FrameInput, FrameOutcome, TileView};
use pe_app::view::transform::ViewTransform;
use pe_app::view::viewer::visible_tiles;
use pe_app::worker::{Done, Job, LoadedPhoto, Worker};
use pe_color::IccProfile;
use pe_engine::{
    EditDoc, Renderer, ScanMemory, ScreenPath, TileCache, TileId, Tone, ToneStage, cache_budget,
    encode, level_for, scan_budget,
};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// The window's limit (viewer.rs).
const UPLOADS_PER_FRAME: usize = 8;
const FRAME: Duration = Duration::from_micros(16_667);

fn main() -> ExitCode {
    let usage = "usage: redraw_bench <scan> [--levels-only] [--no-histogram] [--viewport WxH] [--seconds N] [--screen file.icc]";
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
    match run(
        &file,
        viewport,
        levels_only,
        with_histogram,
        seconds,
        screen.as_deref(),
    ) {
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
        let doc = photo.state.doc();
        let (w, h) = photo.renderer.output_size(doc, 0);
        let t = ViewTransform::fit([w, h], viewport);
        let levels = photo.scan.level_count();
        let level = level_for(t.zoom, levels);
        let ids = visible_tiles(&photo.renderer, doc, &t, viewport, level);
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
    worker: &'a Worker,
    renderer: Arc<Renderer>,
    fit: &'a Fit,
    display: IccProfile,
}

impl Viewing<'_> {
    fn frame(&mut self, doc: &Arc<EditDoc>, now: Instant) -> FrameOutcome {
        let renderer = &self.renderer;
        let fit = self.fit;
        let visible = |level: u8| visible_tiles(renderer, doc, &fit.t, fit.viewport, level);
        self.view.frame(
            &FrameInput {
                now,
                key: DrawKey {
                    photo: 1,
                    version: 0,
                    display: self.display.hash(),
                    linear: fit.t.zoom < 1.0,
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
            },
            self.worker,
            &mut NoTextures,
        )
    }

    /// Draws `doc` whole, with frames as fast as they come; returns how
    /// long it took from its start.
    fn redraw(&mut self, doc: &Arc<EditDoc>) -> Result<Duration, String> {
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut generation = None;
        loop {
            let outcome = self.frame(doc, Instant::now());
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

/// The stand-in for Task 10's histogram: one at a time, on its own thread,
/// the latest waiting request replacing an older one.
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

    fn run(&self, renderer: &Renderer, ids: &[TileId]) {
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
            let bins = histogram(renderer, &doc, ids);
            std::hint::black_box(bins);
            let mut made = lock(&self.made);
            made.0 += 1;
            made.1 += begun.elapsed();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Counts every pixel of the tiles `ids` after tone, per channel, in 256
/// perceptual bins.
fn histogram(renderer: &Renderer, doc: &EditDoc, ids: &[TileId]) -> Vec<[u32; 256]> {
    let stage = renderer.tone_stage(&doc.tone);
    let ch = usize::from(renderer.channels());
    let out_ch = stage.as_ref().map_or(ch, |s| usize::from(s.out_channels()));
    let mut bins = vec![[0u32; 256]; out_ch];
    for id in ids {
        let Ok(tile) = renderer.working_tile(doc, *id) else {
            continue;
        };
        let toned;
        let pixels: &[f32] = match &stage {
            Some(stage) => {
                let mut out = vec![0.0f32; tile.len() / ch * out_ch];
                stage.apply(&tile, &mut out);
                toned = out;
                &toned
            }
            None => &tile,
        };
        for px in pixels.chunks_exact(out_ch) {
            for (c, v) in px.iter().enumerate() {
                let bin = (encode::encode(*v).clamp(0.0, 1.0) * 255.0).round() as usize;
                bins[c][bin] += 1;
            }
        }
    }
    bins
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
    let display = match screen {
        None => IccProfile::srgb(),
        Some(file) => {
            let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
            IccProfile::from_bytes(&bytes).map_err(|e| format!("{}: {e}", file.display()))?
        }
    };
    let ram = total_ram();
    let home = tempfile::tempdir().map_err(|e| e.to_string())?;
    let home = home.path();
    let dirs = AppDirs {
        config: home.join("config"),
        cache: home.join("cache"),
        data: home.join("data"),
        documents: home.join("documents"),
    };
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
        worker: &worker,
        renderer: Arc::clone(&photo.renderer),
        fit: &fit,
        display: display.clone(),
    };
    // Drawn once with no tone (so the working tiles are made and cached,
    // as for a photo already on screen), then with the tone.
    viewing.redraw(&Arc::clone(photo.state.doc()))?;
    let base = base_tone(levels_only);
    let toned = {
        let mut doc = (**photo.state.doc()).clone();
        doc.tone = base.clone();
        Arc::new(doc)
    };
    viewing.redraw(&toned)?;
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
        toned_times.push(viewing.redraw(&Arc::new(doc))?);
        thread::sleep(Duration::from_millis(200));
        // The same document again, as a new one: every tile is drawn again
        // from the cached working tiles, with no tone.
        plain_times.push(viewing.redraw(&Arc::new((*plain).clone()))?);
        thread::sleep(Duration::from_millis(200));
    }
    let (toned_redraw, plain_redraw) = (median(toned_times), median(plain_times));

    // The stage alone over the same pixels, on one core.
    let stage = ToneStage::new(&base, channels).ok_or("the tone is identity")?;
    let mut stage_best = Duration::MAX;
    for _ in 0..3 {
        let begun = Instant::now();
        for id in &fit.ids {
            let tile = photo
                .renderer
                .working_tile(&toned, *id)
                .map_err(|e| e.to_string())?;
            let out_ch = usize::from(stage.out_channels());
            let mut out = vec![0.0f32; tile.len() / usize::from(channels) * out_ch];
            stage.apply(&tile, &mut out);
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
        let ids = fit.ids.clone();
        scope.spawn(move || for_histograms.run(&renderer, &ids));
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
            let outcome = viewing.frame(&doc, Instant::now());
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
        "              histogram stand-in{}: {made} made, {:.1} ms each",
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
