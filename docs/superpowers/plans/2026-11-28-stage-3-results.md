# Stage 3 results

## Task 1: Mac speed follow-up

Measurement only. No code under `crates/` was changed (every temporary patch was reverted; `git diff --exit-code crates/` is clean). Raw files are in the session scratchpad (`.../scratchpad/`, named below).

**Machine:** Apple M1 Pro, 10 cores (8 performance + 2 efficiency), macOS (Darwin 25.5.0), rustc 1.99.1, branch `stage-3-negative-conversion`.
**Power:** on battery (`pmset -g batt`: "Battery Power", 84%) at the start, for the first baseline run and the profile run. The Mac was on **AC power** from the block-size runs onward (checked before and after each batch). The rate did not move between the two states (battery baseline 28.8; AC baselines 28.6, 28.6, 28.8), so the difference does not matter for the findings, but it is recorded.

**Bench:** `cargo run --release -p pe-app --example redraw_bench -- samples/35mm-colour/Lots.tif` (five-tool drag: balance, Levels, master curve, saturation, vibrance; the master gamma is dragged). Lots.tif is 2285 x 1517; fit view 1920 x 1080 at 64.1%, level 0 of 4, 15 tiles, 3.47 Mpx. During the drag almost every edit (142 of 144) is drawn at the coarser level (level 1, about 0.87 Mpx), so that is the cost that counts.

### Step 2: where the time goes

**How it was taken.** `xctrace` needs full Xcode, so macOS's `sample` was used. Build with symbols, run a 40 s drag, sample 25 s of it (taken well after the single-redraw phase, so only the drag is in it):

```
CARGO_PROFILE_RELEASE_DEBUG=true cargo build --release -p pe-app --example redraw_bench
redraw_bench samples/35mm-colour/Lots.tif --seconds 40 &
sample <pid> 25 -file sample-lots-drag.txt
dsymutil target/release/examples/redraw_bench -o redraw_bench.dSYM   # to turn call-site addresses into stage.rs line numbers (atos)
```

Raw output: `/private/tmp/claude-1747013318/-Users-ste-r/cf06f47f-79ed-45cc-a0c3-5e653b2ef756/scratchpad/sample-lots-drag.txt` (16,219 samples per thread). The analysis script is `.../scratchpad/analyse.py`. Sampling slows the bench (24.1 edits/s while sampled, against 28.8 unsampled); the shares below are what is being compared, not the rate.

**Whole picture.** Averaged over the sample, 6.77 of the 10 cores were busy: the nine tile threads 5.76, the histogram thread exactly 1.00 (it is never idle; each histogram takes about 1.3 s and the next waits for it), the main thread 0.01. So 3.2 cores were idle. The percentages below are shares of that busy CPU time (all 109,748 busy samples = 100%).

| Where the time goes (busy CPU, drag phase) | Tile threads | Histogram thread | Both |
|---|---|---|---|
| Levels (the gamma `pow`, `stage.rs:370`, `LevelsPlan::apply`) | 27.7% | 4.0% | **31.7%** |
| Saturation and vibrance (`SaturationPlan::apply_with_tables`, `hue_with_tables`, `stage.rs:380`; most of it is `pow`) | 29.9% | 4.1% | **34.0%** |
| Balance gains + encode (`encode_f64`, a `pow` per channel, `stage.rs:365`) | 13.7% | 1.9% | **15.6%** |
| Curves (`Spline::eval`, `stage.rs:375`) | 5.9% | 1.1% | **7.0%** |
| Colour transform (the fast display path `FastDisplay::apply`) | 3.1% | none | **3.1%** |
| Quantise/dither to 8 bits (`quantize_u8`) | 1.7% | none | **1.7%** |
| Histogram counting (`Histogram::count`) | none | 3.7% | **3.7%** |
| Other (rayon glue, allocation, copies, tile cache) | 3.1% | none | **3.1%** |

Reading it by the question asked:

- **Balance + encode before Levels: about 15.6%** of drag CPU (13.7% on the tile threads, 1.9% on the histogram thread). Balance itself is only a multiply by the gain; the cost is the three `pow` calls of the encode.
- **Levels + Curves: about 38.7%** (31.7% + 7.0%).
- **Saturation and vibrance: about 34.0%**, the biggest single block and not touched by a Levels-only drag step.
- **Colour transform (Little CMS replacement, the fast display path) + quantise: about 4.8%.** It is small.
- **Other, including the histogram's own counting: about 6.8%.**
- `pow` alone is 43.0% of all busy CPU (leaf time in `libsystem_m`); with its stub, 44.2%.
- Almost everything is in `ToneStage::apply`: 76.8% of busy CPU inclusive on the tile threads, 11.6% more in `apply_with_curves_input` on the histogram thread.

**Top 15 by self time** (share of busy CPU; `pow` is the system maths library's):

| # | Function | Self |
|---|---|---|
| 1 | `pow` (libsystem_m; by call site: Levels ~29%, encode ~14%, saturation, rest) | 43.0% |
| 2 | `SaturationPlan::apply_with_tables` (two inlined variants) | 13.8% + 3.5% |
| 3 | closures inlined into `display_tile_and_path_with` (`FnMut::call_mut`, mostly the stage's row loop) | 8.1% |
| 4 | `ToneStage::apply` (the per-row loop, block code) | 6.7% |
| 5 | `Spline::eval` (Curves) | 6.4% |
| 6 | `hue_with_tables` (saturation) | 5.1% |
| 7 | `FastDisplay::apply` (colour transform) | 3.1% |
| 8 | `Histogram::count` | 2.6% |
| 9 | `quantize_u8` | 1.7% |
| 10 | `display_tile_and_path_with` closure | 1.6% |
| 11 | `ToneStage::apply_with_curves_input` (histogram thread's own loop) | 1.5% |
| 12 | `DYLD-STUB$$pow` | 1.2% |
| 13 | `_platform_memmove` | 0.7% |
| 14 | `Renderer::display_tile_and_path_with` | 0.5% |
| 15 | `Renderer::count_histograms` | 0.1% |

**Top by inclusive time** (share of busy CPU):

| Function | Inclusive |
|---|---|
| `Renderer::display_tile_and_path_with` (all tile drawing) | 82.5% |
| `ToneStage::apply` | 76.8% |
| `pe_app::worker::render_tile` (the part run from the worker's own jobs) | 46.8% (the rest is rayon's help from other threads) |
| `pow` | 43.0% |
| `SaturationPlan::apply_with_tables` | 31.2% |
| `Renderer::count_histograms` (histogram thread, all of it) | 14.8% |
| `ToneStage::apply_with_curves_input` | 11.6% |
| `hue_with_tables` | 7.2% |
| `Spline::eval` | 6.4% |
| `FastDisplay::apply` | 3.1% |

Raw `sample` output has no line-level inclusive numbers for inlined code, so the inclusive stage splits above come from the call-site addresses turned into `stage.rs` lines.

**The pacing, which matters more than the shares.** The bench draws a frame 60 times a second and an edit is drawn when its tiles are all done. The unsampled Lots run gives (three of the runs below, all the same shape):

```
edit-to-drawn ms: p10 31.9  p50 33.3  p90 35.1  p99 83.5  max 104
63 of 144 edits over 33.4 ms
```

That is: a typical edit takes two frames (33.3 ms), so about 30 a second is the ceiling at this render cost; the shortfall to 28.6 is from edits that slip by a millisecond or two (p90 35.1) and a few that take five frames (p99 83 ms). For comparison, the same photo with Levels alone (`--levels-only`, stage alone 238 ms against 589 ms) draws 58.0 and 58.2 edits a second with p50 16.7 ms: one frame. BAD.tif (smaller coarse level, 0.57 Mpx) gets 44 to 54 a second, mostly one frame. So the edit cost sits between one and two frames for Lots, and the rate takes either of two values (about 30 or about 60), not a smooth value.

Two further measurements, to see how the rate reacts to CPU:

- `--no-histogram` (frees the histogram thread's core): 28.6, 28.8, 28.4 edits/s (p50 33.3 ms) against 28.6 to 28.8 with it. The rate did not move even with one more core free.

### Step 3: row block size

`BLOCK` in `crates/pe-engine/src/tone/stage.rs` was changed from 64 to 32, 128 and 256, with the build otherwise the same (`cargo build --release -p pe-app --example redraw_bench`, no debug symbols); each build's binary was copied aside and the four binaries were run **interleaved**, round by round (64, 32, 128, 256, then again), so that drift on the machine falls on all sizes alike. The file was put back to 64 at the end.

**Tile hash.** The bench has no hash option, so a temporary patch (not kept; copy in `.../scratchpad/bench-hash.patch`) was added to `redraw_bench.rs`: after the run, with `TILE_HASH=1`, it draws every fit-view display tile (15 tiles for Lots, 12 for BAD) through `Renderer::display_tile` for six fixed gamma values, for the five-tool tone and for Levels alone, and prints one blake3 hash over all the tile bytes for each tone. (The drag itself cannot be hashed: which tile is drawn at which level depends on timing.) It also printed the edit-to-drawn percentiles. The patch was reverted.

**Hash comparison.** Identical for all sizes in all runs:

| Photo | Tone | blake3 (all tiles) | Runs matching |
|---|---|---|---|
| Lots.tif | five-tool | `7b93bd206406c48d447442c922a356c3a68ddfaf8d51dff99cc9071611edc610` | 12 of 12 (4 sizes x 3 runs) + the first baseline |
| Lots.tif | Levels alone | `a06188844c68db650320443c65bccfb06bd7856f8711ba0e46d0d2d3ac0ea15b` | 12 of 12 + the first baseline |
| BAD.tif | five-tool | `dda064fea67e2d9774809e9e54b35d2eb72e5c0dd99f593624ac3ac4a2d67469` | 14 of 14 |
| BAD.tif | Levels alone | `b66ba49ea4d1a16108f26bb5382575091301b79a0b553b3a76176292d581d5c6` | 14 of 14 |

**Lots.tif, five-tool drag, edits drawn a second** (AC power; the drag is 5 s, so one edit is 0.2/s and the figures come in steps of 0.2):

| BLOCK | Run 1 | Run 2 | Run 3 | Median edit to drawn (ms) | p90 (ms) | Stage alone, one core (ms) | Output |
|---|---|---|---|---|---|---|---|
| **64** (now) | 28.8 | 28.6 | 28.6 | 33.3, 33.3, 33.3 | 35.1, 35.6, 35.5 | 588.5, 586.4, 585.9 | baseline |
| 32 | 28.6 | 28.4 | 28.6 | 33.1, 33.2, 33.2 | 35.5, 35.8, 35.4 | 588.6, 587.9, 587.5 | identical |
| 128 | 28.4 | 28.6 | 28.4 | 33.4, 33.2, 33.2 | 35.3, 35.5, 35.4 | 588.4, 585.3, 584.0 | identical |
| 256 | 28.8 | 28.4 | 28.8 | 33.1, 33.1, 33.3 | 35.8, 35.5, 35.5 | 586.0, 714.6 (one disturbed run), 591.3 | identical |

All sizes lie within 28.4 to 28.8 and none is quicker than 64 on all three runs. The stage run alone on one core, which has no pacing in it, is 584 to 591 ms for every size (except the one 714.6 ms run for 256, which looks like something else running on the Mac): the block size makes no measurable difference to the work itself.

**BAD.tif, five-tool drag** (`samples/120-colour/BAD.tif`; fit level 2 of 5, 12 tiles, 2.28 Mpx):

| BLOCK | Run 1 | Run 2 | Run 3 | Stage alone, one core (ms) |
|---|---|---|---|---|
| **64** | 43.8 | 53.0 | 51.6 | 378.6, 376.4, 375.3 |
| 32 | 46.6 | 50.8 | 51.4 | 383.4, 377.7, 377.0 |
| 128 | 50.2 | 53.6 | 48.6 | 377.0, 374.8, 379.0 |
| 256 | 51.0 | 51.6 | 48.6 | 377.4, 375.3, 375.3 |

BAD varies a lot from run to run (43.8 to 53.6) at every size, because its edits land on one-frame or two-frame cadence by chance. An earlier single BAD run (64: 29.2; 256: 47.8, taken in the first minutes of the AC period) shows how wide that spread is, and was not repeated since the three-run table above replaces it. No size is consistently quicker.

**Verdict: no block size is kept. 64 stays.** None of 32, 128 or 256 is quicker on all three runs, on either photo, and the stage's own time on one core is the same to within 1%. The output is bit-identical for all (the same hash), so this is a null result, not a regression.

### Conclusion

The profile says the time is arithmetic, mostly `pow`: Levels 31.7%, saturation/vibrance 34.0%, balance + encode 15.6%, Curves 7.0%, and only 4.8% for the colour transform and 8-bit quantising. Caching the encoded Levels input would remove at most the balance + encode share, about 15.6% of the drag's CPU (13.7% on the tile threads), and only on steps where just Levels changes; it does nothing for saturation or the other tone steps, and Levels' own `pow` still runs. It is unlikely to lift the five-tool drag from 28.6 to 30 by itself: the Lots drag is paced at two 60 Hz frames per edit (p50 33.3 ms), so 30/s is a ceiling that the rate approaches only when every edit finishes inside its two frames, the shortfall comes from edits slipping by a millisecond or two and from a few five-frame outliers (p99 83 ms), not from the CPU running out, and giving the drag a whole extra core (`--no-histogram`) left the rate unchanged at 28.4 to 28.8. A 15% cut also falls far short of the 40% or so needed to bring the five-tool render under one frame (the Levels-only drag, whose stage costs 40% of the five-tool stage, does reach about 58/s). A cache would also cost memory (the encoded values are 64-bit floats, about 83 MB for this fit view's pixels at full level, and one per tile level), and it would have to give the same output bit for bit. If Billy wants a speed gain on this drag, the larger shares are saturation/vibrance (34%) and Levels' `pow` (31.7%), not block size and not the colour transform; the cheapest next test would still be the outside reviewer's cache, but it should be judged by the p50/p90/p99 edit times and not by the edits-a-second number alone, which moves in steps of two frames. No block size should be kept.

### Outcome (decision 199)

Ste chose to stop at measurement (28 November): no code change, Steps 4 and 5 not done, 28.6 stays accepted (decision 164). See the handover, decision 199.

### Odd things noticed

- The Mac changed from battery to AC power between the first baseline/profile and the block-size runs; recorded above, no effect seen.
- The histogram thread is busy 100% of the drag (1.3 s per histogram, one waiting at a time), so it holds one of the 10 cores for the whole drag; removing it changes nothing in the rate.
- One run of the 256 block size showed 714.6 ms for the one-core stage (others 584 to 591 ms); an outside disturbance, not a size effect.
- The bench prints the rate only to a 0.2 step (5 s drag); the p50 and p90 edit times are the better comparison. For a finer rate, run with `--seconds 20`.

## PC step 33: the PC switches to this branch

28 November, at `2309cdb` (code as at `9e9a842`, after Task 2).

- fmt, clippy (`-D warnings`) and licences pass.
- `cargo test --workspace --no-fail-fast`: **1103 passed, 0 failed, 4 ignored**, first run (PC 1075/0/4 before stage 3, plus the 28 tests Tasks 1 and 2 added). Mac at the same code: 1121/0/10.
- Golden images: `git diff --exit-code crates/pe-engine/tests/golden/` gives no output.

## Task 9: conversion redraw on the real drag path (Mac, step 2)

30 November. Bench code `9b5aa11`, `f741e83`, `d831199` (one Opus check: CHANGES NEEDED, fixed, re-checked, approved; three small follow-ups taken). Release build. Raw output: `.../scratchpad/t9/out-<scan>-<setup>.txt` (session scratchpad, not kept).

**Machine:** Apple M1 Pro, 10 cores, 34.4 GB of RAM (tile cache budget 4,295 MB, scans and levels 8,590 MB), built-in Liquid Retina XDR screen (ProMotion, up to 120 Hz). **Power: on battery** for all twenty runs (93 % at the start). Task 1 found no difference between battery and mains on this Mac.

**How it was run.** `redraw_bench --raw <scan> [--with-tone | --split | --hz 120]`. The bench opens the scan **through a `Session`** (a hard link in a temporary folder, so nothing is written beside the scan), waits for Auto, and draws at fit in a 1920 × 1080 view with the app's own tile logic (`TileView`), at 60 frames a second (or `--hz`), uploading at most 8 tiles a frame, as the window does. Each drag is 5 s of `StartDrag` / one `EditDrag` a frame / `EndDrag`, the panel's path: **exposure** −3 → 3 over 100 steps and back; **contrast** −60 ↔ 60; **the red channel's black point** (`shadow_balance[0]`) −100 ↔ 100. Saves are settled before each drag. Histograms are asked for as the viewer asks for them (only when the drawn document is still the current one). The plan's build time (`Develop::build`) is timed for the same step values after each drag, off the frame thread. "Tone set" is the stage 2 bench's five-tool tone (balance, Levels, a master curve, saturation, vibrance) on top of the conversion. Generated scans are written by `make_raw` (Task 9's own example; fixed seed).

**Scans.** `64_Bit_HDRi_RAW.tif` (35 mm, Ste's, 4,569 × 3,018); `64BitRAW_Task7_negative.tif` (120, Ste's, 7,913 × 7,143); generated: a 120 frame 5,500 × 6,800 (224 MB), a three-frame 120 strip 5,500 × 16,500 (545 MB), a six-frame 35 mm strip with sprocket holes 29,000 × 3,000 (522 MB).

### The view's ceiling (found by the check)

A drag can't be drawn faster than the window can upload its tiles: **frames a second ÷ (visible tiles ÷ 8, rounded up)**. At 60 Hz a view of 9 to 16 tiles needs two frames per edit, so **its ceiling is 30 edits a second, however fast the drawing is**. Both 120 scans and the 35 mm frame fit at 12 to 16 tiles, so at 60 Hz "30 on the Mac" is the ceiling with no margin; the bench now prints the ceiling, and the rate from the first edit's start to the last drawn (30.0 when at the ceiling; `drawn ÷ seconds` reads 29.8). The strips fit at 3 or 4 tiles (level 4), so their ceiling is 60 (120 at 120 Hz). This Mac's screen runs at up to 120 Hz, where the ceiling for 12 to 16 tiles is 60. The same ceiling applied to stage 2's tone drags (Lots: 15 tiles); it is the window's 8-uploads-a-frame rule (stage 2), not the conversion.

### Results

Edits drawn a second for the three drags (exposure / contrast / red black point); "coarser" counts edits the app drew one level down (decision 65: two sharp redraws in a row over 42 ms send the rest of the drag one level coarser).

| Scan | Fit (level, tiles) | No tone, 60 Hz | Tone set, 60 Hz (coarser) | Split view, 60 Hz | No tone, 120 Hz | Single redraw, tone / none |
|---|---|---|---|---|---|---|
| 35 mm raw (Ste's) | 1, 15 | 58.6* / 29.8 / 29.8 | 28.6 / 29.0 / 28.6 (almost all coarser) | 29.8 / 29.8 / 29.8 | 54.8 / 56.2 / 56.4 | 122 / 27.5 ms |
| 120 raw (Ste's) | 2, 16 | 29.8 / 29.8 / 29.8 | 31.2 / 30.0 / 30.8 (all coarser) | 29.8 / 29.8 / 29.8 | 43.2 / 44.8 / 43.0 | 88 / 23 ms |
| 120 frame (generated) | 2, 12 | 29.8 / 29.8 / 29.8 | 37.0 / 33.0 / 37.8 (all coarser) | 29.8 / 34.0* / 54.8* | 59.2 / 59.6 / 58.4 | 78 / 16 ms |
| 120 three-frame strip | 4, 3 | 59.8 / 58.2 / 58.8 | 59.2 / 58.4 / 59.2 | 58.8 / 57.4 / 57.8 | 103.8 / 99.0 / 98.2 | 35 / 15 ms |
| 35 mm six-frame strip | 4, 4 | 50.4 / 58.0 / 56.6 | 58.6 / 59.0 / 58.8 | 58.6 / 58.4 / 59.4 | 100.8 / 105.0 / 102.6 | 34 / 14 ms |

\* The drag fell to the coarser level by chance (two slow sharp redraws in a row), which raises the rate; the other drags of the same run stayed sharp at the ceiling. No edit in any run was drawn with a part missing.

| Scan | Open to first sharp converted view (loaded, Auto done, sharp) | Peak memory after open → at end (system high-water mark) | Plan build, median (longest) |
|---|---|---|---|
| 35 mm raw | 0.12–0.17 s (0.09, 0.12, 0.17) | 261 → 298 MB | 0.93–0.95 ms (4.7) |
| 120 raw | 0.22–0.25 s (0.17, 0.20, 0.25) | 698 → 720 MB | 0.95 ms (1.6) |
| 120 frame | 0.13–0.20 s | 411 → 435 MB | 0.95 ms (1.9) |
| 120 three-frame strip | 0.25–0.36 s | 794 → 803 MB | 0.94 ms (5.8) |
| 35 mm six-frame strip | 0.28–0.40 s | 788 → 795 MB | 0.93 ms (8.1) |

The sampled resident memory (every 20 ms) and the system's high-water mark (`getrusage`) agreed in every run. The open-to-sharp times are with the scan already in the computer's file cache (each scan had just been written or opened before); a first open after a restart reads the file from disk and is slower.

### Reading it

- **No tone set: the conversion drag is at the view's ceiling in every case**: 30 a second at 60 Hz for the frames (the ceiling), 57 to 60 for the strips, and 43 to 60 at 120 Hz (Ste's 120 frame, 16 tiles, reaches 43 to 45 of its 60: there the drawing, about 23 ms a redraw, is the limit). The conversion itself is cheap: a whole redraw of a conversion change with no tone is 14 to 28 ms.
- **Tone set: the stage 2 tone stage is the cost**, as the plan expected (A18): a whole sharp redraw takes 78 to 127 ms, so the app draws the drag one level coarser and keeps 29 to 38 edits a second (the 35 mm frame 28.6 to 29.0, just under 30). This is the same tone stage cost Task 1 measured and decision 199 accepted (28.6 on Lots); the conversion adds 14 to 28 ms of the redraw. **Step 3: no code change** — the time is in the tone stage (Task 1's profile: `pow` in Levels, saturation and the encode), not the conversion, and the conversion's plan is built in about 1 ms.
- **Split view** changes nothing measurable (the before side holds still during a conversion drag, as the plan says). Note for Task 14: the before side of a raw negative is still the unconverted negative (`before_doc` doesn't carry the conversion yet); B5 is Task 14's.
- **Open to sharp: 0.1 to 0.4 s on the Mac**, against the laptop's target of 6 s (step 4 measures the laptop).
- **Peak memory: under 0.8 GB for both strips**, against the 2.5 GB limit, with this Mac's large budgets (the laptop's are smaller, which caps its caches lower; step 4 measures it).
- **Plan build: about 0.95 ms median**, longest 8.1 ms, under Task 4's 10 ms.

### Step 3

Nothing changed. Every drag with no tone set is at its view's ceiling; with tone set the time is the stage 2 tone stage (Task 1, decision 199). Numbers reported, target not relaxed: **with tone set, the 35 mm frame's conversion drag is 28.6 to 29.0 a second on this Mac at 60 Hz (drawn one level coarser)**.

## Task 9: PC step 35

30 November, at `c6f3719` (code as at `d5bb1ab`). Release build of `redraw_bench` and `make_raw`. Raw output: `Desktop\Claude\t9\out-<scan>-<setup>.txt` (outside the repository, not kept).

**Machine:** the laptop, AMD Ryzen 5 5500U with Radeon graphics, 12 logical cores (11 drawing tiles). The bench's first line: **7.9 GB of RAM; tile cache 993 MB, scans and levels 1986 MB** (Windows reports 7.4 GiB). Screen 1920 × 1080 at **60 Hz** (so there are no 120 Hz runs). **Power: on mains** for all runs (98 % at the start).

**Gates.** fmt, clippy (`-D warnings`; the bench's Windows `PeakWorkingSetSize` code builds and works) and licences pass; golden images unchanged. `cargo test --workspace --no-fail-fast`: **1263 passed, 1 failed, 8 ignored**. The failure is `develop.rs` `many_tiles_during_a_conversion_drag_on_a_small_pool`: it hits its 30 s deadline every time (five of five alone), with both pool threads busy throughout (19.9 CPU-seconds in 10 s), and passes in release in 20.4 s and 21.7 s. It is too slow on the laptop, not frozen. Written down in the handover and not fixed on the PC; Ste chose to go on with the speed runs.

**Scans.** `64_Bit_HDRi_RAW.tif` (35 mm, Ste's) and the three generated ones. `64BitRAW_Task7_negative.tif` is not on the laptop, so Ste's 120 scan was not run.

### Results

Edits drawn a second for the three drags (exposure / contrast / red black point), all at 60 Hz. No edit in any run was drawn with a part missing.

| Scan | Fit (level, tiles; ceiling) | No tone (coarser) | Tone set (coarser) | Split view (coarser) | Single redraw, tone / none |
|---|---|---|---|---|---|
| 35 mm raw (Ste's) | 1, 15; 30 (coarser level 6 tiles, 60) | 58.8 / 59.0 / 59.0 (all but 2) | **18.8 / 18.8 / 18.8** (all but 2) | 58.8 / 59.0 / 58.8 (all but 2 or 3) | 155 / 23 ms |
| 120 frame (generated) | 2, 12; 30 (coarser level 4 tiles, 60) | 57.0 / 44.2 / 55.0 (276, 154, 256 of 285, 221, 275) | 28.6 / 26.8 / 27.2 (all but 2) | 58.4 / 57.4 / 38.2 (288, 278, 103 of 292, 287, 191) | 102 / 16 ms |
| 120 three-frame strip | 4, 3; 60 | 59.8 / 59.8 / 59.8 (none) | **30.0 / 30.0 / 30.0** (none) | 59.8 / 59.8 / 59.8 (none) | 21–24 / 4–5 ms |
| 35 mm six-frame strip | 4, 4; 60 | 59.8 / 59.8 / 59.8 (none) | **30.0 / 30.0 / 30.0** (none) | 59.8 / 59.8 / 59.8 (none) | 23 / 4–5 ms |

| Scan | Open to first sharp converted view (file already in memory) | Peak memory after open → at end (system high-water mark) | Plan build, median (longest) |
|---|---|---|---|
| 35 mm raw | 0.23–0.52 s (0.52, 0.23, 0.23) | 217–219 → 231–232 MB | 3.6–4.0 ms (10.4) |
| 120 frame | 0.30–0.35 s | 369 → 372–373 MB | 3.7–4.0 ms (7.7) |
| 120 three-frame strip | 0.50–0.55 s | 761 → 761 MB | 3.7–4.0 ms (6.2) |
| 35 mm six-frame strip | 0.58–0.60 s | 756 → 756 MB | 3.7–4.6 ms (13.6) |

The sampled working set (every 20 ms) and Windows' own high-water mark (`PeakWorkingSetSize`) agreed to within 25 MB in every run.

**A first open from disk** (item 5): the laptop restarted at 19:32 on 30 November (on mains, 100 %), then, before anything else, `redraw_bench --raw ..\t9\frame120.tif --open-raw`: **open to sharp 0.82 s** (loaded at 0.67 s, Auto done at 0.73 s, sharp with the conversion at 0.82 s), against the target of under 6 s. Peak memory 375 MB after the open. Claude Code was running, but it doesn't read the scan.

### Reading it

- **The 15 a second target is met everywhere.** The lowest is the 35 mm frame with tone set, 18.8 a second.
- **No tone set, the frames run faster than on the Mac, by drawing coarser.** A sharp redraw here takes about 50 ms (35 mm frame) or 33 ms (120 frame), so decision 65 sends most of the drag one level down, where the ceiling is 60. The Mac stayed sharp at its ceiling of 30. The 120 frame is between the two: in some drags it went coarser only part of the way (44.2, and 38.2 in a split view).
- **Tone set, the 35 mm frame is 18.8 a second, against the Mac's 28.6 to 29.0.** Even at the coarser level each edit takes 50 ms (three 60 Hz frames). The whole sharp redraw is 155 ms, against the Mac's 122. As on the Mac, the cost is the stage 2 tone stage (Task 1, decision 199), not the conversion: with no tone, the same redraw is 23 ms.
- **The strips with tone set stay sharp but give 30 a second, against the Mac's 59.** A sharp edit takes 33 ms (two frames) because the redraw, about 23 ms, no longer fits in one 16.7 ms frame. It never reaches the 42 ms rule, so the drag doesn't go coarser.
- **Split view** changes little, except one 120-frame drag (38.2) that stayed sharp for longer.
- **Peak memory: under 0.8 GB for both strips**, against the 2.5 GB limit, with the laptop's smaller budgets.
- **Plan build: median about 3.8 ms, four times the Mac's 0.95.** The longest went over Task 4's 10 ms three times in 36 drags (10.4, 10.3 and 13.6 ms). The builds are timed off the frame thread while tiles are drawing, so they share the cores with tile work.

**PC step 36** (the Task 9 test change, decision 214; run on the laptop on 30 November at `1457be9`): `many_tiles_during_a_conversion_drag_on_a_small_pool` **passed**, 24.18 s (the handover expected about 35 to 40 s; it failed at 30 s before, so it now has headroom). `cargo test --workspace --no-fail-fast`: **1264 passed, 0 failed, 8 ignored** (73 test-result lines), as expected.

## Task 9: milestone check, Mac (30 November, Ste)

On a copy of `64_Bit_HDRi_RAW.tif` (folder `Desktop/Milestone check`), release build at `0eac29e`. **All four pass.**

1. **Opens as a positive:** yes, too fast to time by eye (the bench says 0.1 to 0.2 s; target under 6 s on the laptop).
2. **Souped ticked, closed, reopened:** the badge "Souped: colour kept as shot, no automatic correction" is there after the reopen.
3. **Export and reopen:** the exported file matches the app (colour, size, orientation, no damage, Souped respected).
4. **Auto alone:** a fair starting point.

**Finding (for the milestone review, not a fault):** the top bar also shows "No film border found: the film base was estimated". This scan has only a thin line of border along the top, which Auto doesn't take as a border (it needs a proper band of lines and pixels to read a steady colour from, `auto.rs`), so it estimates the base, as designed (call C8). Which rule rejected the line has **not** been measured. Ste keeps borders on every frame, and his 120 scan reads as `Border`. Owed on the laptop: the same four checks (PC step 37).


### Laptop (30 November, Ste)

On a copy of `64_Bit_HDRi_RAW.tif` (folder `Desktop\Milestone check`), release build at `3391ec1`. **All four pass.**

1. **Opens as a positive:** yes, in under 6 s (Ste, by eye; not timed more closely).
2. **Souped ticked, closed, reopened:** the Souped badge is still there after the reopen. Once Souped was ticked, both badges (Souped, and "No film border found") showed in the app.
3. **Export and reopen:** the exported file matches the app. Neither badge is in the exported file, as expected (badges are drawn by the app, not part of the image).
4. **Auto alone:** a fair starting point.


## Task 10: the Negative Conversion panel, Mac hand check (1 December, Billy on copies)

Release build at `de686d4`, run through the real app with mouse control, on copies of `Milestone-copy.tif` (a raw colour negative) and a developed black-and-white sample. Mac tests 1312/0/14.

| Step | Result |
|---|---|
| 1 Panel after Film Setup, raw negatives only | Pass (a developed B&W photo has no panel) |
| 2 Base swatch and source | Pass ("Film base: estimated") |
| 3 Exposure drag, one Cmd+Z | Pass (to 1.60, back to 0.00 in one step) |
| 4 Typing 0.33 | Pass (shows 0.35; one Cmd+Z back) |
| 5 Red Shadows to the end and back to 0 | Pass (picture bytes identical to before) |
| 6 Auto keeps Exposure; Detect | Auto kept exposure; Detect and Auto's single undo step not checked by eye |
| 7 Off / On | Pass (raw negative shown; On identical to before); tone tools while Off not checked by eye |
| 8 Reset | Pass (exposure 0.00, base kept) |
| 9 Use for this roll | Message "Saved as this roll's setting" appears in the notices pop-up (count 1 to 2); the next scan's use of it could not be told apart (two copies of one file) |
| 10 Grey raw negative | Not tried: no scan yet. Automated test `balance_rows_are_hidden_for_a_grey_scan` passes. Owed |
| 11 No profile picker in Film Setup | Pass |

### PC step 38: done 1 December (1294 passed, 0 failed, 8 ignored at `ba767c2`); same hand-check results as the Mac, details in the handover.

## Task 9 closed: split view with the held before side (2 December, Mac, at `57c5361`)

Task 14 made the before side carry the conversion (and hold still during a conversion drag), so the split-view numbers had to be taken again. Release `redraw_bench --raw <scan> --split` and the same without `--split`, all five scans (Ste's 35 mm and 120, generated 120 frame, three-frame 120 strip, six-frame 35 mm strip), no tone set, 60 Hz, nothing else running. Edits drawn a second (exposure / contrast / red black point):

| Scan | Split view | Not split |
|---|---|---|
| 35 mm raw (Ste's) | 29.8 / 29.8 / 29.8 | 29.8 / 29.8 / 29.8 |
| 120 raw (Ste's) | 29.8 / 29.8 / 29.8 | 29.8 / 29.8 / 29.8 |
| 120 frame | 29.8 / 29.8 / 29.8 | 29.8 / 29.8 / 29.8 |
| 120 three-frame strip | 59.6 / 59.8 / 59.8 | 59.8 / 59.8 / 59.8 |
| 35 mm six-frame strip | 59.8 / 59.8 / 59.4 | 59.6 / 59.6 / 59.6 |

Every drag sat at the view's ceiling (30 for the frames, 60 for the strips), none drawn coarser, none with a part missing. **The held before side costs nothing measurable.** Not measured: with tone set, and the Windows laptop (the split drag was not part of PC step 42).

## Task 16: infrared fixtures, Mac (2 December, S3-ENG-M2)

The generator (`NegSpec::ir`, default off, so no existing file changes) and `make_raw --ir` now write a full-size 16-bit grey infrared page after the picture, as SilverFast's 64 Bit HDRi RAW has. Test `a_generated_negative_can_carry_a_full_size_infrared_page`: the page is recognised, `scan.ir` has the picture's dimensions, a plain negative has none. The IR page's content is a cheap clear-film pattern with a little noise and dust; it is for size, memory and time, not for dust-removal quality. These are **measured with the page present** (`open_bench` prints `infrared: yes`); earlier RGB-only figures are not these.

Mac, release build, one process per run, cold files made just before:

| Fixture (size, file) | Open to all levels | Ledger / peak, open only | Export (16-bit LZW, original size) | Peak with export |
|---|---|---|---|---|
| 120 frame, 5500 × 6800, 299 MB | 0.119 s | 373.7 / 376.8 MB | 1.57 s | 508.6 MB |
| 120 three-frame strip, 5500 × 16500, 726 MB | 0.265 s | 907.5 / 910.2 MB | 4.11 s | 1044.2 MB |
| 35 mm six-frame strip, 29000 × 3000, 696 MB | 0.244 s | 870.0 / 872.8 MB | 8.29 s | 1629.0 MB |

All under the 2.5 GB target. PC figures still owed (laptop, same three files; `make_raw <kind> <out> --ir`).

## Task 17 step 3: speed on the Mac, with the infrared page (2 December, at `9aa110c` code)

Headless `redraw_bench --raw <scan> [--with-tone]` (the window's own pacing, 60 Hz, 1920 × 1080 at fit, 5 s drags: exposure, contrast, red black point), release build, Mac 10 cores, 34.4 GB. The three generated scans carry the full-size 16-bit infrared page (the S3-ENG-M2 fixtures; RGB-only figures from before are not these). **Not the in-app `--debug` figures** (the app was not driven): the bench is the same pacing code headless. The drag column is the three drags' edits drawn a second; "coarser" is edits drawn at the coarser level.

| Scan | Fit view (level, tiles) | Open to sharp | Peak memory (open / end) | Drag, no tone | Drag, with tone |
|---|---|---|---|---|---|
| 35 mm raw (Ste's, 4569 × 3018) | level 1, 15 | 0.14 s | 258 / 288 MB | 29.8, 29.8, 29.8 (0 coarser) | 29.2, 29.0, 28.8 (about 98 % coarser) |
| 120 raw frame (Ste's, 7913 × 7143) | level 2, 16 | 0.25 s | 686 / 715 MB | 59.0, 29.8, 56.0 (mostly coarser on the first and third) | 30.0, 29.6, 31.0 (about 98 % coarser) |
| 120 frame, generated, IR (5500 × 6800) | level 2, 12 | 0.19 s | 479 / 503 MB | 29.8, 29.6, 29.6 (0 coarser) | 39.4, 36.8, 36.0 (about 99 % coarser) |
| 120 three-frame strip, generated, IR | level 4, 3 | 0.35 s | 961 / 982 MB | 59.0, 59.2, 57.8 (0 coarser) | 59.2, 59.0, 59.2 (0 coarser) |
| 35 mm six-frame strip, generated, IR | level 4, 4 | 0.37 s | 959 / 967 MB | 58.6, 59.0, 59.2 (0 coarser) | 59.2, 59.8, 59.6 (0 coarser) |

Targets met: open to sharp under 6 s (all under 0.4 s); peak memory under 2.5 GB (all under 1 GB; the export peaks with the infrared page are in "Task 16: infrared fixtures"); a conversion drag at fit view at least 15 (Mac at least 30 as drawn edits a second, or the 30 ceiling where frames draw sharp). **Where it falls under 30:** the two real frames with tone set, **28.8 to 29.2 on the 35 mm raw**, drawn mostly at the coarser level (the 60 Hz ceiling is 30 for 12 to 16 tiles, and tone's full redraw is about 100 ms). This is the Mac tone-heavy figure that decision 215 already accepts as the Stage 3 exception (28.6 to 29.0); the figures are inside that. The first and third 120 raw drags with no tone ran at 59 and 56 because they were drawn at the coarser level, whose ceiling is 60.

Stage 2's developed scans, drag with tone: Lots 28.6 (the long-standing figure), BAD 45.6 edits a second. Unchanged from stage 2.

Not measured here: pan and zoom, the open of an 8-bit 35 mm scan and the export of a 120 frame as the app does them (the generated 120 frame's export is 1.57 s, in "Task 16"), the in-app `--debug` lines, and the Windows laptop. The PC repeats this table in PC step 43 (add `redraw_bench --raw` runs on its three files).

## Task 17 step 3: in-app figures, Mac (2 December, release build at `200d47c`)

Taken in the real app (`pe-app --debug`) on copies in a temporary folder (deleted afterwards), at Ste's go-ahead: Billy launched it, clicked and pressed keys with small scripts (`osascript` for keys, a Swift event poster for mouse moves, drags and clicks) and read the `--debug` hover text from screenshots. Export timed from the click on the dialog's Export button to the finished file appearing (the app writes it under a temporary name and renames at the end), so it includes about 0.4 s of the click itself.

| Photo | Open to sharp (readout) | Photo buffers | Export, TIFF 16-bit LZW, full size, the scan's own profile |
|---|---|---|---|
| 8-bit 35 mm (`Lots`) | 0.24 s (1.92 s as the first photo after launch, which includes starting the window) | 14 MB | not run |
| 120 raw frame (Ste's, 7913 × 7143) | 0.26 s | 565 MB | about 2.4 s, 284 MB file |
| 120 frame, generated, IR (5500 × 6800) | 0.18 s | 374 MB | about 1.5 s, 163 MB file |
| 120 three-frame strip, generated, IR | 0.33 s | 907 MB | about 3.6 s, 419 MB file |

These agree with the headless bench (0.25, 0.19, 0.35 s open; the generated frame's export 1.57 s there). The app's resident size after opening all four and exporting three was **1.89 GB** (checked with `ps`), under 2.5 GB.

**Zoom:** with the pointer parked on the readout, eight Cmd+= and eight Cmd+- presses showed the drawing cost at **0.7 to 0.9 ms a frame**; the frames-per-second and gap lines were limited by how fast the keys could be sent, so they are not a speed result. **Pan: not measured.** The readout is a rolling one-second window and a drag needs the pointer, so a reading taken after a drag (45 frames in the last second, about 0.6 s after a 4 s drag) is not a steady rate. The headless bench's drag figures stand for drawing speed; a pan-specific bench would be needed for more. The readout's "longest gap" sat at 251 to 254 ms in every reading, including at rest, so it reflects the app idling between redraws, not a stall.

Plan item "pan and zoom, the app's own export timing, the `--debug` lines" is therefore **done for open, zoom cost, export and memory; pan stays open** (Ste's call whether a pan bench is wanted).

## PC step 43: infrared fixtures, drag speed and pan (2 December, laptop, release build, code as at `f281872`)

The laptop: AMD Ryzen 5 5500U (12 threads), 7.4 GB of RAM, AMD Radeon graphics, screen 1920 × 1080 at 60 Hz. Gates first (step 42): fmt, clippy (`-D warnings`), licences (bans, licenses, sources) pass; `git diff --exit-code crates/pe-engine/tests/golden/` gives no output; `cargo test --workspace --no-fail-fast`: **1387 passed, 0 failed, 8 ignored** (Mac 1405/0/14; the 18 Mac-only tests again). Fixtures made with `make_raw ... --ir` in `..\t16` (outside the repo): `frame120-ir.tif` 299 MB, `strip120-ir.tif` 726 MB, `strip35-ir.tif` 696 MB; each `infrared: yes`.

**Open and export (`open_bench`, one process per run).**

| File | Open to all levels | Ledger | Peak, open only | Export (16-bit LZW, full size) | Peak with export |
|---|---|---|---|---|---|
| frame120 (5500 × 6800) | 0.21 s | 373.7 MB | 379 MB | 5.65 s (183 MB) | 479 MB |
| strip120 (5500 × 16500) | 0.55 s | 907.5 MB | 912 MB | 9.10 s (446 MB) | 1014 MB |
| strip35 (29000 × 3000) | 0.41 s | 870.0 MB | 875 MB | 13.49 s (481 MB) | 1121 MB |

**Conversion drag (`redraw_bench --raw`, three drags each, edits a second drawn; whole output kept in `..\t16\bench-*.txt`, not committed).**

| File, setup | Fit view | Open to sharp | Drag 1 / 2 / 3 | Drawn coarser (of ~290 or ~140) | Peak |
|---|---|---|---|---|---|
| frame120 | level 2, 12 tiles | 0.35 s | 57.6 / 58.4 / 58.4 | 281 / 288 / 288 | 442 MB |
| frame120, tone | level 2, 12 tiles | 0.35 s | 28.8 / 27.6 / 28.2 | 142 / 136 / 139 | 445 MB |
| strip120 | level 4, 3 tiles | 0.55 s | 59.8 / 59.8 / 59.8 | 0 | 935 MB |
| strip120, tone | level 4, 3 tiles | 0.55 s | 30.0 / 30.0 / 30.0 | 0 | 937 MB |
| strip35 | level 4, 4 tiles | 0.65 s | 59.8 / 59.8 / 59.8 | 0 | 930 MB |
| strip35, tone | level 4, 4 tiles | 0.63 s | 30.0 / 30.0 / 30.0 | 0 | 930 MB |

No drag had a part missing. The ceiling line: the frame's fit level is 30 (12 tiles, 8 uploads a frame at 60 Hz), its coarser level 60; the strips' fit level is 60.

**Pan on a raw strip (3c).** `pe-app --debug`, Ctrl+1 for 100 %, Space held and the left button dragged back and forth for about 4.5 s (a PowerShell driver sending a mouse move every 16 ms), the `--debug` overlay cropped three times during the drag: `strip120-ir.tif` **60, 60, 61 frames in the last second; longest gap 18, 80, 63 ms**; `frame120-ir.tif` **61 and 59 frames in the last second; longest gap 27 and 78 ms** (first and third readings; the middle capture was not read). Drawing cost 1.9 to 2.4 ms a frame. The gaps over about 60 ms coincide with the readings the driver itself took (a window capture mid-drag stalls the window); a gap that large did not show in the first reading of either file, taken as the first capture. So I cannot separate the capture's own stall from the app's: **a finding to look at, not tuned**, as the plan says. The frame rate is 30 or better by a factor of two.

**Reading it.** Every target holds: peak memory under 2.5 GB (worst 1.12 GB, with an export of the 35 mm strip), open to sharp under 6 s (worst 0.65 s), every drag at least 15 a second (lowest 27.6, the 120 frame with tone set, drawn coarser; same cause as the Mac's 28.8 and decision 215: tone's full redraw against the 8-uploads-a-frame ceiling of 30).

## PC step 44: the two new golden files (2 December, laptop, release, at `824da1a`)

`cargo test --release -p pe-engine --test golden`: **11 passed, 0 failed**. `conversion_colour.tif` and `conversion_bw.tif` both match with **largest difference 0** (tolerance ±2/65535), the same as the Mac. The five older files are unchanged (largest difference 0, and 1 for `tone_colour.tif`). Nothing regenerated; `git status` clean.

## Task 17 step 3: in-app figures, laptop (2 December, release build at `f39c206`)

`pe-app --debug` launched once per photo, on copies in a temporary folder (deleted afterwards); Billy took the `--debug` overlay from window captures at Ste's go-ahead.

| Photo | Open to sharp (readout) | Photo buffers | While zooming (ten Ctrl+= presses, 90 ms apart) |
|---|---|---|---|
| 8-bit 35 mm (`Lots.tif`) | 0.25 s | 14 MB | 61 frames in the last second, drawing 2.3 ms a frame, longest gap 78 ms |
| 120 raw frame (Ste's `64BitRAW_Task7_negative.tif`) | 0.40 s | 565 MB | 61 frames, 2.6 ms a frame, longest gap 46 ms |
| 35 mm raw (`64_Bit_HDRi_RAW.tif`) | 0.22 s | 138 MB | 60 frames, 1.0 ms a frame (an earlier run of the same, 1.3 ms), longest gap 62 ms |

All open well under the 6 s target and the buffers are far under 2.5 GB. Zoom holds 60 frames a second. The longest gaps (46 to 78 ms) include the capture's own stall, as with the pan readings in PC step 43. The export of Ste's real 120 frame was not timed in the app on the laptop (the generated 120 frame's export is 5.65 s headless, PC step 43). **Step 3 on the laptop is otherwise complete:** open, drag rate, pan, zoom, strips (memory, open, drag, export) and peak memory are all measured and inside their targets.

**Task 17 state:** Steps 1 and 2 done (Mac and PC golden files match). Step 3 done on both machines (the one gap above). Steps 4 to 6 wait for Ste: the Google Drive round trip needs both machines on this branch and a copy of a converted raw negative; his acceptance of the benchmark (Task 16, which also still waits for his side-by-side with SilverFast); the stage reviews.

## PC hand check: grey raw negative and souped raw copy (2 December, Billy drove the app on copies, release build at `f39c206`)

Copies of `Raw\64_Bit_HDRi_RAW BlackandWhite.tif` and `...BW Soup.tif` in a scratch folder (deleted afterwards); the originals untouched; at Ste's go-ahead.

- **Task 10 step 10 (grey raw negative): pass.** `bw.tif` opens as a clean converted positive, the Negative Conversion panel shows Film base ("from the border"), Pick base, Detect, Auto, Exposure, Contrast, Black, White, Trim… and Use for this roll, **with no Red/Green/Blue balance rows**. Exposure drag to 1.70 brightens the picture; one Ctrl+Z gives 0.00 with Undo greyed and Redo lit (one step). Auto on this scan changes nothing and adds no undo step (as the Mac test says).
- **Grey export: pass.** The Soup copy exported at full size, 16-bit LZW TIFF, scan's own profile: header read back as **4662 × 3085, 16 bits, one sample per pixel, black-is-zero**, so it is written grey.
- **Task 10 step 9 (souped copy, Use for this roll): pass.** On `soup.tif` (film "Black-and-white negative", base "estimated"): tick Souped, drag Exposure to 1.15, *Use for this roll*. A fresh copy `soup2.tif` in the same folder, opened in a new run of the app, started with **Souped ticked and Exposure 1.15**, with the base still "estimated". So for souped film the whole conversion is handed on, as designed.
- **Not done:** Ste's judgement of Auto's black and white points against SilverFast on the two grey scans (the Soup's black point is exactly 0.0), and whether the grey Soup picture is what he wants. The two scans converted look plausible (BlackandWhite: leaves with a black rebate; Soup: streaks and bubble marks), nothing is clipped on the histogram by eye.
- **Slip:** a click meant for the settings area landed on Export… and opened its window; no harm (the export went to the scratch folder).

## PC hand check: Tasks 13 and 14 (2 December, Billy drove the app on copies, release build at `e0fbd12`)

Copies in a scratch folder (deleted afterwards): the 35 mm raw (`a.tif`), Ste's 120 raw frame (`c.tif`), the grey raw negatives (`bw.tif`, `soup.tif`) and an 8-bit positive (`pos.tif`); the three presets made (Test stock, Test base, Border base) removed from `Documents\PhotoEditor\Presets`; Ste's other presets untouched.

**Task 13, all eight steps pass.** (1) Save settings starts with Negative conversion and Film base unticked. (2) Applying "Test stock" (saved from a.tif at Exposure 1.05, Contrast 26) to c.tif set 1.05 and 26 and left its base label ("from the border"); one Ctrl+Z undid it. (3) Film-base preset saved with only Film base ticked. (4) Applying a base saved from a.tif's estimated base to c.tif changed its label to "estimated" (an estimated base stays estimated), Exposure untouched, one Ctrl+Z restored "from the border". With a base saved from c.tif's measured border applied to a.tif the label read **"from a preset"**, again one Undo back. (5) Estimated stays estimated: shown by the first of those. (6) On the grey scan both colour base presets are greyed out in the menu and the colour stock is skipped with "it fits only a raw negative of the same kind (colour or black-and-white)"; on the positive the base presets are greyed and applying the stock says "this photo isn't a raw negative". (7) Copy from previous photo, from a.tif to c.tif, offered "Negative conversion (with film base)", copied Exposure 1.05, Contrast 26 and the estimated base, one Undo reverted it. (8) After an untouched photo (soup) was looked at, Copy from previous offered **c.tif**, the last photo that was really edited, not the untouched one. The Mac's greyed "No other photo has been edited yet" cannot show here because other photos had been edited. "Keeps its own trim" not tried (no trimmed photo set up).

**Task 14, all six steps pass, including the one the Mac could not do.** (1) **Holding `\`** (key held by a script repeating the key-down every 33 ms): a "Before" label shows, the picture stays a positive (not orange), release returns to normal. (2) Split view: both sides are pictures, labelled Before and After. (3) Dragging Exposure to 2.85 in split view: mid-drag the left side stayed at the old exposure and the right followed; after letting go the left matched. (4) Conversion switched off: both sides show the orange negative and the panel greys out. (5) Ctrl+Shift+N with the panel scrolled out of sight brought the panel up, a second press folded it; the same on the grey negative; nothing on the positive. (6) With the Soup's notice the badge stayed one line "1 notice" at window widths 1700, 1300, 1000 and 800. At narrow widths the other top-bar buttons clip ("Turn ri", "Befor", "Before |"); that is the existing layout, not the badge.

No faults found.

## Task 16 step 1 and 2 (grey, first run): the editor's Auto against SilverFast (2 December, PC, `spikes/silverfast-benchmark`)

**The tool** (`spikes/silverfast-benchmark`, not a workspace member; `run <silverfast.tif> <raw scan> <out dir>`, about 30 s): opens the raw negative through the engine, asks Auto (`AutoMode::Start`, nothing else touched), exports the whole frame at full size as 16-bit grey (Gray Gamma 2.2), lines the SilverFast file up with it (scale and offset by lightness correlation on 1/16, 1/4 and full-size copies, reported), then reports ΔE 2000, the signed lightness difference and a table by tone, and writes `compare.txt` and `compare.png` (SilverFast | editor | difference). **Grey only so far**: both files are read as Gray Gamma 2.2 (SilverFast says `GammaMakernotes="2.2"`), taken to CIE L* (D50 white); for neutrals ΔE 2000 is the lightness difference over its `S_L`, worked exactly, so no profile conversion and no Little CMS. A colour version needs one.

**The pair** (Ste, 2 December): `samples/Raw/64_Bit_HDRi_RAW BlackandWhite.tif` (the raw negative, 4721 × 3061, re-saved LZW-compressed that day, still marked raw) and `samples/Raw/PostiveCompare (Negative).tif` (SilverFast's own 8-bit conversion of the same frame, 4552 × 3061, `HDRScan=No`). `PostiveCompare.tif` (4721 × 3061, 8-bit, flat) is not used: it looks like a Positive-mode scan of the negative, not a conversion.

**Alignment found:** scale 0.9995, SilverFast's crop starts 79 px right and 14 px down in the editor's frame; lightness correlation over the overlap 0.9862. Compared at 1/4 size over 804,090 pixels (92.4 % of SilverFast's frame, its outer 2 % left out).

**Auto's conversion on this frame:** base 0.2331 from Border; black 0.0292, white 0.9103; exposure 0, contrast 0.

**Result: Auto is darker than SilverFast at every tone.** ΔE 2000: mean **7.85**, 95th 18.32, 99th 20.56, worst 28.51. Mean signed lightness (editor − SilverFast) **−10.08 L\***.

| SilverFast L\* | share | SilverFast | editor | editor − SF | mean ΔE |
|---|---|---|---|---|---|
| 0–10 | 11.6 % | 5.1 | 3.3 | −1.8 | 1.11 |
| 10–20 | 22.0 % | 15.3 | 9.3 | −6.0 | 3.86 |
| 20–30 | 25.2 % | 24.9 | 16.1 | −8.8 | 6.14 |
| 30–40 | 17.0 % | 34.5 | 22.2 | −12.3 | 9.34 |
| 40–50 | 9.4 % | 44.6 | 29.1 | −15.5 | 13.09 |
| 50–60 | 6.2 % | 54.6 | 36.7 | −17.9 | 17.06 |
| 60–70 | 3.9 % | 64.7 | 44.8 | −19.9 | 18.91 |
| 70–80 | 2.4 % | 74.4 | 53.1 | −21.4 | 17.93 |
| 80–90 | 1.6 % | 84.9 | 64.5 | −20.4 | 15.00 |
| 90–100 | 0.8 % | 93.9 | 84.2 | −9.7 | 6.41 |

**Reading it (a hypothesis, nothing tuned).** The shapes match (correlation 0.986), so this is tone, not geometry. In linear light the editor holds about half of SilverFast's light through the mid and upper tones (editor Y over SilverFast Y: about 1.9 at L\* 15, 2.4 at L\* 45, 2.0 at L\* 85), and less than that only in the deepest shadows (about 1.5 at L\* 5). So Auto's picture is close to **one stop darker** than SilverFast's, with the highlights ending below white (the brightest tenth of a percent averages L\* 84 against 94). The 0.8 % of the frame in the top bin and the 11.6 % in the bottom bin are fine. Whether SilverFast's own tone is the right target is Ste's call (Task 16 step 3); the plan's levers are the print curve (C3: `RANGE`, `HEADROOM`, the pivot) and Auto's end points (C4: the 0.1 % and 99.9 % points and the 2 % margin), tuned with Ste watching and checked on the other frames. One frame, one grey scan: the constants are not to be moved on this alone.

**Not done:** the same for the Soup (no SilverFast version of it), a colour pair (no SilverFast conversion of a colour frame yet), step 2b (fit-view against full-size conversion), and the Mac run of the tool.

## Task 16 step 2: Mac (2 December, M1 Pro, at `bf6c66b`)

Ran Mac step 45 as written: pull, `cargo build --release` in `spikes/silverfast-benchmark` (18 s), then `run` on the palm trees pair (13 s).

**Identical to the PC.** Auto's line: base 0.23311208 from Border, black 0.029218655, white 0.9103425, exposure 0, contrast 0. Alignment: scale 0.9995, offset 79 right and 14 down, correlation 0.9862 (stages 1 to 3 give 80/16, 78/14, 79/14, as on the PC). ΔE 2000: mean 7.85, 95th 18.32, 99th 20.56, worst 28.51 at (3156, 2768). Mean lightness difference −10.08 L\*. The ten-bin table matches the PC's row for row (−1.8, −6.0, −8.8, −12.3, −15.5, −17.9, −19.9, −21.4, −20.4, −9.7). No difference between the machines; nothing tuned. Outputs in `Desktop/Claude/mac-bench` (outside the repo).

Step 3 (whether SilverFast's lighter look is the target) is still Ste's call.


## Task 16 step 1 and 2, colour pair (2 December, PC)

**Files.** `samples/Raw/ColourCompareSilver.tif` (SilverFast's own conversion: 8-bit RGB, embedded sRGB profile, 4552 × 3061, SilverFast 9.2.9) and `samples/Raw/ColourCompareRaw.tif` (the same frame as a 16-bit raw negative, 4552 × 3061, no profile). The subject is a multiple exposure of a smiling boy (dark overall; a lot of skin). Both files are in git (the raw one as `ColourCompareRaw.zip`, 90 MB, lossless: unzip it into `samples/Raw/`; the raw `.tif` is 120 MB, over GitHub's 100 MB limit).

**Method.** `spikes/silverfast-benchmark` now also handles colour: `run <SilverFast.tif> <raw.tif> <out dir>`. The editor side is exactly the grey run's route (`SourceFile::open`, `load_scan` with the identity linearizer, `Renderer::auto_conversion(.., AutoMode::Start, ..)`, nothing else touched, level 0 only) but exported as 16-bit **sRGB**, original size. Both files are read as sRGB, taken to linear light, averaged to 1/4 size, converted to CIE Lab (D65 white) and compared with the full CIE ΔE 2000. Alignment as before (it found scale 1.0005 and a 1 px shift: the frames are the same). `info <file>` prints a file's size, type, ICC profile and software. The tool was driven from the command line, not the app window: it makes the same engine call the app makes when a raw negative opens.

**Auto's own result:** base (0.0731, 0.0280, 0.0108) **from `Estimated`** (the frame has no usable film border, so Auto inferred the base rather than measured it); black (0.0, 0.0024, 0.0144), white (0.3715, 0.3428, 0.4079); exposure 0, contrast 0. About 68 s on the PC.

**Result (the 92.4 % of the frame inside the outer 2 %; 804 090 pixels at 1/4 size).** ΔE 2000: **mean 9.09, 95th 18.18, 99th 23.24, worst 47.19.** Mean signed difference, editor minus SilverFast: L\* −1.41, a\* +3.09, **b\* −7.87**. Correlation of lightness 0.953 at full size (0.998 at 1/16).

| SilverFast L\* | share | SF L\* | SF chroma | editor chroma | dL\* | da\* | db\* | mean ΔE |
|---|---|---|---|---|---|---|---|---|
| 0–10 | 6.9 % | 7.7 | 11.6 | 13.5 | −0.6 | +4.5 | −2.5 | 6.51 |
| 10–20 | 38.6 % | 15.6 | 9.0 | 12.4 | −1.2 | +5.2 | −4.9 | 7.88 |
| 20–30 | 36.1 % | 24.0 | 7.9 | 12.6 | −1.2 | +3.9 | −7.7 | 8.69 |
| 30–40 | 9.4 % | 34.2 | 11.2 | 15.3 | −2.0 | +1.3 | −13.1 | 11.45 |
| 40–50 | 4.1 % | 44.5 | 20.6 | 14.7 | −3.0 | −5.0 | −16.6 | 13.92 |
| 50–60 | 2.2 % | 54.4 | 30.1 | 15.4 | −3.3 | −10.2 | −20.0 | 16.10 |
| 60–70 | 1.2 % | 64.7 | 39.1 | 17.0 | −3.2 | −15.1 | −23.3 | 17.53 |
| 70–80 | 0.9 % | 74.7 | 41.0 | 16.9 | −1.9 | −14.1 | −24.8 | 17.63 |
| 80–90 | 0.6 % | 84.5 | 39.7 | 18.0 | +0.3 | −5.9 | −23.9 | 15.30 |
| 90–100 | 0.1 % | 92.5 | 37.3 | 17.5 | +1.6 | +0.8 | −21.3 | 11.88 |

**Reading it (a hypothesis, nothing tuned).** Unlike the grey pair, **lightness is close** (editor about 1 to 3 L\* darker; the grey frame was a stop out). The difference is **colour**: Auto's picture is **bluer** (b\* lower by 5 in the shadows, by 20 to 25 from the mid tones up) and **much less saturated in the skin and highlights** (chroma 15 to 18 against SilverFast's 30 to 41). In the picture (`bench-colour/compare.png`, SilverFast | Auto | difference) SilverFast's skin is warm and orange, Auto's is cool and grey-blue; the shadows differ least. The difference panel is mostly grain, brightest on the skin highlights. Candidates, none tested: (1) Auto balances each channel's end points separately (black and white per channel), which pulls a warm subject toward neutral; SilverFast keeps the warm cast; (2) the base was `Estimated`, not measured; (3) colour management: the editor takes the converted positive as linear Adobe RGB (C2) and writes sRGB, while SilverFast's file is sRGB by its own route, so part of the gap may be the profile step. One frame; the constants are not to be moved on this alone. Whether SilverFast's warmer look is what Ste wants is his call (Task 16 step 3).

**Not done:** the Mac run (step 46), Ste's side-by-side judgement, a pair with a measured film base (this frame has no border).


## Task 16, colour pair: the border and the base checked (2 December, PC, at the commit that follows `12ea29e`)

Ste looked at `ColourCompareRaw.tif` in the app and said the film edge is a border along the top, right and bottom (it is the film's own edge, not the holder). Checks, all on the PC:

1. **The app agrees with the tool.** On a copy, after Ste reset and pressed Auto, the panel reads "Film base: estimated", exposure 0.00, with the notice "No film border could be confirmed". Same as `silverfast-benchmark` (base from `Estimated`). Ste's own pick had been base (0.06667, 0.02601, 0.00966) and exposure 0.90 (read from the copy's edits file).
2. **Where the border is** (`silverfast-benchmark profile <raw.tif>`: mean linear level along lines in from each edge, middle half of the frame): the borders are **thin and only a little clearer than the picture**. Top: about 18 px at (0.066, 0.024, 0.008) against 0.055 inside (a density step of about 0.08). Bottom: about 38 px at (0.061, 0.022, 0.007) against 0.050 (about 0.09). Right: about 45 px at (0.073, 0.030, 0.013) against 0.049 (about 0.17). **Left: no step at all** (level 0.065 flat for 175 px; the picture runs to the edge). The frame is 4552 px wide, so the bands are 0.4 to 1 % of it.
3. **The sides disagree on the base**: blue is 0.008 at the top and 0.013 on the right (60 % more), red 0.066 against 0.073. The right edge sits by the orange flare in the picture (light leak or fogged edge, my guess, unconfirmed). Ste's pick agrees with the top. Auto's estimated base (0.0731, 0.0280, 0.0108) matches the right edge, not the top. Why Auto will not confirm any of the three is not yet traced (thin bands, small steps, and sides that disagree are all candidates; the rules are long, `auto.rs` module notes).
4. **A better base does not close the colour gap.** Re-run with Ste's picked base given as the roll setting (`SF_BASE="0.06667338,0.02601236,0.0096632335"`, which the tool now reads): ΔE mean **10.64** (95th 19.35, worst 48.59), against 9.09 with the estimated base. Mean difference editor minus SilverFast: L\* −6.35, a\* +2.52, b\* −9.30. Auto's black points all went to 0 and the picture got darker (dL\* −5 to −7 through the shadows and mids). The picture is still bluer and the highlights still much less saturated (editor chroma 17 to 19 against SilverFast's 37 to 41). So the base is **not** what makes the editor cooler; with this base, Auto is also darker than with the estimate.

**What this does and does not say.** The base cannot explain the gap on this frame; it is something in how Auto and the print curve set the three channels' end points and the colour strength (not tested), or the profile step. Auto's inability to confirm a border on a frame that has one on three sides is a separate fault to look at. Nothing in the engine has been changed. Next, if Ste agrees: trace why Auto does not confirm the top and bottom bands; try each channel's end points alone; a version of the comparison that gives SilverFast and the editor the same white point.


## Task 16, colour pair: why no border, and the colour levers tried (2 December, PC)

All with the estimated base (what the app does), unless stated. Engine unchanged; the tool reads `SF_LINK`, `SF_EXPOSURE`, `SF_CONTRAST` (applied after Auto) for these tries. Baseline: ΔE mean 9.09, signed difference L\* −1.41, a\* +3.09, b\* −7.87.

| Try | ΔE mean | 95th | L\* | a\* | b\* |
|---|---|---|---|---|---|
| Auto as it is | 9.09 | 18.18 | −1.41 | +3.09 | −7.87 |
| Auto with Ste's picked base (previous section) | 10.64 | 19.35 | −6.35 | +2.52 | −9.30 |
| Every channel given the same black and white (`SF_LINK`) | 14.37 | 25.35 | −1.93 | +9.88 | −16.89 |
| Contrast +30 | 13.23 | 22.34 | −6.41 | +6.58 | −12.92 |
| Exposure +0.5 | 9.84 | 18.97 | +3.19 | +3.54 | −9.01 |

**Reading it.** Each lever moved the result the wrong way or not at all. In particular, Auto's per-channel end points are already pulling the picture **toward** SilverFast: forcing one black and one white for all channels makes it much bluer (b\* −16.9). So SilverFast's picture is **warmer and more saturated than any of these**; its warm cast in the skin is kept where Auto neutralises it. No single global lever tried closes the gap. This is a difference of look, not an obvious fault in one constant. A fit of how SilverFast maps each channel (a per-channel curve against Auto's) would be the next measurement; not done.

**Why Auto finds no border (one experiment).** In a throwaway copy of the engine (deleted after), `REBATE_BAND` 0.08 → 0.04 and `EDGE_STEP` 0.15 → 0.05 (the guess from the profile: the top and bottom bands step only about 0.06 to 0.09 in density, under both): Auto still returns `Estimated` (base 0.0754, 0.0310, 0.0132, nearer the right edge, black and white points shifted; ΔE mean 9.31). **So those two thresholds are not the whole reason.** The other candidates from the `auto.rs` notes: one side alone (the right band, the only one with a clear step) needs evidence that it is not bare light, and there is none (nothing clipped, no holes, no holder); the right band's blue slope (0.0130 to 0.0121 over 40 px) may read as a light-leak gradient; the left side has no border at all. Not traced further. Ste may judge that this is by design (decision 205: one side alone, unclipped, no evidence gives no base), in which case the notice's advice (pick the base with the eyedropper) is the intended route.


## Task 16, colour pair with the full border (2 December, PC)

**Files.** `samples/Raw/ColourCompare_Raw_FullFrame.tif` (16-bit raw negative, 4732 × 3103; in git as `ColourCompare_Raw_FullFrame.zip`, 94 MB, lossless) and `ColourCompare_Silver_FullFrame.tif` (SilverFast's conversion, 8-bit sRGB, 4719 × 3084, 48 MB). Ste: this is as much border as the holders allow. The two sizes differ (the alignment found scale 1.0006, SilverFast pixel (x, y) at editor (1.0006x + 6, 1.0006y + 11), correlation 0.927).

**Auto:** base (0.0747, 0.0285, 0.0110) **`Estimated` again**; black densities (0.0056, 0.0061, 0.0172), white (0.3771, 0.3469, 0.4055); exposure 0, contrast 0.

**Result (839 553 pixels at 1/4 size, 92.4 % of the SilverFast frame):** ΔE 2000 **mean 10.18, 95th 20.27, 99th 25.46**; signed difference editor minus SilverFast L\* −1.16, a\* +3.15, **b\* −7.98**. The ten-bin table has the same shape as the tighter crop's (editor chroma 12 to 18 against SilverFast's 9 to 42; b\* −2 in the deepest shadows to −26 in the highlights). **More border changed nothing in the colour result** (tighter crop: mean 9.09, L\* −1.41, a\* +3.09, b\* −7.87).

**The borders, from `profile`:** top: a dark holder 0 to about 28 px, then a border band about 25 px wide at (0.0653, 0.0242, 0.0082) against 0.0555 inside (step about 0.07 in density); bottom: about 38 px at (0.0615, 0.0222, 0.0072) against 0.051 (about 0.08); **left: about 145 px at (0.0711, 0.0261, 0.0090) against 0.0655 inside (only about 0.036)**; right: about 75 px at (0.0745, 0.0300, 0.0128) against 0.0498 (about 0.175), blue falling from 0.0142 to 0.0121 across the band. **The four borders do not share one level**: red 0.0615 to 0.0745, blue 0.0072 to 0.0128 (right border 1.8 times the bottom in blue). So no single "base" is read off the edges with confidence by the machine or, I'd say, by eye; Ste's pick matched the top.

**Reading it (hypothesis).** The wide border does not make Auto find one: three of the four steps are small (0.04 to 0.08, under Auto's 0.15), and the one big step (right) is one side alone. The colour gap with SilverFast is the same with or without the border, so it is not a border or base effect. Nothing changed in the engine. Whether SilverFast's warmer rendering is the right target is Ste's call.

## Task 16 step 2: Mac, colour (2 December, M1 Pro, at `c13a3e4`)

Mac step 46. Rebuilt the tool (colour-capable), reran the grey pair first: **unchanged** (ΔE mean 7.85, 95th 18.32, -10.08 L\*, Auto base 0.2331 / black 0.0292 / white 0.9103).

Colour pair (`ColourCompareSilver.tif` against `ColourCompareRaw.tif`): **identical to the PC.** Auto: base 0.0731, 0.0280, 0.0108 `Estimated`; black 0.0, 0.0024, 0.0144; white 0.3715, 0.3428, 0.4079; exposure 0, contrast 0. Alignment scale 1.0005, shift -1, -1 (correlation 0.9532). dE 2000 mean 9.09, 95th 18.18, 99th 23.24, worst 47.19. Mean signed L\* -1.41, a\* +3.09, b\* -7.87. The ten-bin table matches the PC's (b\* gap grows from -2.5 in the darkest bin to about -24 in the brightest; editor chroma stays 12 to 18 where SilverFast's reaches 37 to 41). Outputs in `Desktop/Claude/mac-bench-colour`.

## Task 16: Mac, full frame (2 December, at `c13a3e4`)

Mac step 47 (`ColourCompare_Silver_FullFrame.tif` against `ColourCompare_Raw_FullFrame.tif`): **identical to the PC.** Auto base 0.0747, 0.0285, 0.0110 `Estimated` (no border confirmed); black 0.0056, 0.0061, 0.0172; white 0.3771, 0.3469, 0.4055. Alignment scale 1.0006, offset (6, 11), correlation 0.9269. dE 2000 mean 10.18, 95th 20.27, 99th 25.46, worst 77.07. Mean signed L\* -1.16, a\* +3.15, b\* -7.98. `profile` ran and its output looks like the PC's shape (base-like plateau near 0.075 / 0.030 / 0.013 up to about 70, dropping to about 0.050 / 0.022 / 0.009 past 85). No machine difference; nothing tuned. Outputs in `Desktop/Claude/mac-bench-full`.


## Task 16, colour pair: the channel fit (2 December, PC)

**Method.** `silverfast-benchmark fit <SilverFast.tif> <editor.tif>` (new). On the full-frame pair's aligned pixels (839 553 at 1/4 size, both read as sRGB), it asks how well each simple correction of the **editor's** picture would reproduce SilverFast's, by least squares, and what the fitted numbers are. Mean ΔE 2000 to SilverFast, same pixels:

| Correction applied to the editor's picture | mean ΔE |
|---|---|
| none | 10.18 |
| gain and offset per channel, linear light (no mixing) | 7.13 |
| a tone curve per channel (32 bins, encoded values) | 6.88 |
| 3 × 3 matrix, linear light | 8.71 |
| 3 × 3 matrix plus offset, linear light | 6.91 |
| 3 × 3 matrix plus offset, encoded values | 6.39 |

**What it says.** Most of the gap is **per-channel gain and a shadow offset**; mixing the channels (saturation) adds little (the matrix's off-diagonals are small: red takes 0.06 of green, blue takes 0.03 of green). The fitted per-channel gains, SilverFast over editor, in linear light:

- **Red ×1.405** (offset −0.004), as a density shift −0.148;
- **Green ×0.895** (offset +0.008), +0.048;
- **Blue ×0.436** (offset +0.017), **+0.360**.

Read against Auto's white-point densities (0.377, 0.347, 0.406) that is SilverFast's effective white about (0.23, 0.39, 0.77): **red much earlier, blue much later**. The per-channel tone curves show the same: SilverFast's red climbs faster than the editor's and clips at the top (editor 230 → SF 247, flat from 205); blue climbs about half as fast (editor 163 → SF 114; editor 235 → SF 155); green is close to the editor's, with its shadows lifted by 8 to 12 of 255 (blue's lifted by about 9, red's by none). So **SilverFast does not bring each channel's brightest point to white as Auto does** (C4: white at each channel's 99.9th percentile); it leaves blue well below white and lets red run out, which is the warm cast in the skin and highlights. That is a hypothesis from the numbers, not a test of a changed Auto.

**What is left.** About 6.4 to 7.1 of ΔE remains after any of these fits. I have not measured how much of that is grain, residual misalignment (correlation 0.927) and local tone work by SilverFast (the fits are global); a noise floor from comparing a file with a blurred, shifted copy of itself would tell. **Nothing is tuned and the engine is unchanged.** If the white-point rule is changed, it needs the other frames (the grey pair is unaffected by channel balance) and Ste watching; the lever is Auto's C4 end points (per channel 99.9 % and 0.1 % points less a 2 % margin) and the shadow floor.


## Task 16, second colour frame, with a measured base (2 December, PC)

**Files.** `samples/Raw/ColourCompare_Raw_FullFrame_II.tif` (16-bit raw negative, 4696 × 3085, 125 MB) and `ColourCompare_Silver_FullFrame_II.tif` (SilverFast's conversion, 8-bit sRGB, same size, 48 MB). In git the raw one is zipped and **split in two** (the zip is 112 MB, over GitHub's 100 MB limit): `ColourCompare_Raw_FullFrame_II.zip.part1` and `.part2`; join with `cat ColourCompare_Raw_FullFrame_II.zip.part1 ColourCompare_Raw_FullFrame_II.zip.part2 > ColourCompare_Raw_FullFrame_II.zip`, then unzip into `samples/Raw/` (on the PC the joined file's hash matched the original zip's).

**This frame has a real border.** `profile`: three sides (top about 30 to 60 px, left 0 to about 45 px, right 0 to about 95 px) hold the same clear level, about (0.345, 0.165, 0.055), against 0.17 to 0.20 for the picture; the bottom has no clear band. **Auto found it: base (0.3448, 0.1648, 0.0548) from `Border`**; black (0.0758, 0.0509, 0.0018), white (0.7154, 0.8453, 0.6059); exposure 0, contrast 0. Correlation of lightness 0.984 (alignment scale 1.0005, shift (2, 0)).

**Result (835 848 pixels at 1/4 size):** ΔE 2000 **mean 10.67, 95th 18.54, 99th 20.38, worst 29.10**; signed difference editor minus SilverFast **L\* −12.13**, a\* +0.33, b\* +1.48. **The colour balance is right**: a\* and b\* are within 1.5 of SilverFast overall, and the chroma matches in the bright bins (editor 41 to 77 against SilverFast's 41 to 72). **The picture is much darker**: dL\* −4 in the darkest bin growing to −20 at the 70 to 80 bin, −8.6 in the brightest.

**The fit.** Mean ΔE after: per-channel tone curves **1.93**; 3 × 3 matrix plus offset in encoded values 3.15; gain and offset per channel in linear light 7.02 (gains R 1.305, G 1.347, B 1.215, offsets about +0.045 in all three: nearly the same for every channel); 3 × 3 matrix in linear light 8.23. So the gap is a **tone curve shared by the three channels**, not a colour balance: in encoded values SilverFast is brighter by 25 to 70 of 255 through the shadows and mids (editor 52 → SF 75 to 84; editor 99 → 136 to 155; editor 163 → 189 to 227), converging to white at the top. In light that is about **one to one and a quarter stops** (editor 52 → about 1.3 stops, 99 → 1.2, 163 → 1.0).

**One lever tried: exposure** (the tool's `SF_EXPOSURE`, applied after Auto). **+0.7: mean ΔE 6.06 (L\* −5.04). +1.0: mean ΔE 4.46, 95th 7.43, 99th 11.52, L\* −1.79**, a\* +0.59, b\* +1.84. So on this frame Auto with **one stop more exposure is within ΔE 4.5 of SilverFast**, nothing else changed.

**What the three frames say together (hypotheses, nothing tuned).** (1) Grey frame, border measured: Auto about one stop darker than SilverFast (dL\* −10 on average). (2) This colour frame, border measured: about one to one and a quarter stops darker, colour balance fine, a global lift of exposure removes most of the gap. (3) The first colour frame (base estimated, dark scene, few highlights): lightness close (dL\* −1.4) but the balance was off (warm vs cool; fit gains R ×1.4, B ×0.44). So **the darkness is the repeatable difference; the colour cast of the first frame was not repeated here**, and it may belong to that frame's estimated base and its lack of true highlights (Auto brings each channel's 99.9th percentile to white, which needs something white in the frame). If SilverFast's lift is wanted, the levers are the print curve (C3: `HEADROOM`, `RANGE`, the pivot) and Auto's white point (C4); Ste to judge on the pictures (Task 16 step 3) before anything is moved, and it needs checking on the other frames, not only these. Engine unchanged.

## Task 16: Mac, second colour frame (2 December, M1 Pro, at `bb0d2fb`)

Mac step 48 on `ColourCompare_Raw_FullFrame_II` against `ColourCompare_Silver_FullFrame_II` (raw file joined from its two parts and unzipped; 125 MB).

**Identical to the PC on every figure checked.**
- (a) `run`: Auto base 0.3448, 0.1648, 0.0548 `Border`; black 0.0758, 0.0509, 0.0018; white 0.7154, 0.8453, 0.6059; exposure 0, contrast 0. Alignment scale 1.0005, shift (2, 0), correlation 0.9837. dE 2000 mean 10.67, 95th 18.54, 99th 20.38, worst 29.10. Mean signed L\* -12.13, a\* +0.33, b\* +1.48. Colour balance is close; Auto is darker at every tone (-4 in the darkest bin growing to -20 at L\* 75; -8.6 in the brightest).
- (b) `fit`: per-channel curves only 1.93; 3x3 matrix in linear light 8.23; matrix plus offset (linear) 6.45; gain and offset per channel (linear) 7.02; matrix plus offset (encoded) 3.15.
- (c) `SF_EXPOSURE=1.0`: dE mean 4.46, 95th 7.43, 99th 11.52, correlation 0.9949; mean signed L\* -1.79, a\* +0.59, b\* +1.84.

No machine difference; nothing tuned. Outputs in `Desktop/Claude/mac-bench-II` and `mac-bench-II-exp`.

## Task 16 step 3: Ste's judgement (2 December)

Looking at `compare.png` for the second colour frame (SilverFast | Auto | difference), **Ste prefers SilverFast's picture: "I prefer that bit brighter."** So the target for Auto's starting brightness is SilverFast's, about one stop more than now (grey frame and second colour frame; the first colour frame, with an estimated base, is not a lightness case). Nothing in the engine has been changed yet: the levers are C3 (`HEADROOM`, `RANGE`, the pivot) and C4 (end points); a change would be tried on the grey frame and both colour frames and shown to Ste before it is kept. Not yet judged: the first colour frame's warm skin.

## Task 16: exposure sweep on the grey frame and the second colour frame (2 December, PC)

Ste said the first colour frame is a bad sample (guessed base, nothing bright in it) and is left out. Only the tool's `SF_EXPOSURE` (applied after Auto) was changed; the engine is untouched.

| Exposure added | Grey: mean dE | Grey: dL\* | Colour II: mean dE | Colour II: dL\* |
|---|---|---|---|---|
| 0 | 7.85 | -10.08 | 10.67 | -12.13 |
| +0.7 | | | 6.06 | -5.04 |
| +0.8 | | -3.04 | | |
| +1.0 | 1.55 | -1.07 | 4.46 | -1.79 |
| +1.2 | **1.28** | +0.98 | **4.01** | +0.46 |
| +1.4 | | +3.12 | 4.66 | +2.78 |

Both frames are closest to SilverFast at about **+1.1 to +1.2 stops** (lightness difference near 0 at about +1.1). The grey frame then differs from SilverFast by a mean dE of 1.3 (95th 3.0): nearly identical. Colour II still has 4.0 (the fit says the rest is mostly the shape of the curve in the shadows and the three channels' small differences). **A single shift of about +1.1 stops in Auto's starting picture does most of the work.** Where to put it is a design call (Billy and Ste): Auto's start exposure, or the print curve (C3), which would be a new recipe because stored edits and the golden tests depend on recipe 1. Not changed.

## Task 16: reviewer's answer on Auto brightness, and the review sheet (3 December, Mac)

**The reviewer's answer** (`docs/Reviews/PhotoEditor-stage-3-auto-brightness-response.md`, evidence in `docs/Reviews/auto-brightness-evidence/`, pinned at `e2cce29`): try option A (a start exposure of +1.1 for a first ordinary Auto only) as an experiment; no permanent default and no recipe change yet; B only if the highlights need a different curve; C not as the first lever; about 18 frames (12 to explore, 6 held back) before a permanent default. New finding: at +1.1 the share of output pixels at white (any channel) rises from 0.42% to 5.75% on colour II.

**New tool command** `silverfast-benchmark sheet <silverfast.tif> <raw scan> <out dir>` (spike only, engine untouched): exports Auto at exposure 0, +0.7, +1.0, +1.1, +1.2; **aligns once** (on exposure 0) and keeps that placement and mask for every row; counts output at white at native size (every 8th pixel, outer 2% left out) for the editor **and for SilverFast itself**; writes `sheet.txt`, an overview (1/6 size) and two native-size crops (where +1.1 clips most, where SilverFast is brightest), each plain and with pixels at white marked magenta. PNGs are sRGB-tagged and show true output brightness (the grey frame is drawn from Gray Gamma 2.2 light, not L\* × 2.55). Pictures are in `Desktop/Claude/mac-sheet-grey`, `mac-sheet-colour2`, `mac-sheet-colour1`.

| Frame | Exposure | mean dE | mean dL\* | editor at white (any) | SilverFast at white (any) |
|---|---|---|---|---|---|
| Grey | 0 / +1.0 / +1.1 / +1.2 | 7.73 / 1.51 / **1.28** / 1.33 | -9.94 / -0.89 / +0.13 / +1.17 | 0.10 / 0.81 / 0.93 / 1.06 % | 0.017 % |
| Colour II | 0 / +1.0 / +1.1 / +1.2 | 10.67 / 4.46 / 4.12 / **4.01** | -12.13 / -1.79 / -0.67 / +0.46 | 0.42 / 5.30 / 5.76 / 6.19 % | 0.049 % |
| Colour I | 0 / +1.0 / +1.1 / +1.2 | **10.18** / 13.25 / 13.84 / 14.48 | -1.16 / +8.57 / +9.66 / +10.76 | 0.38 / 1.97 / 2.23 / 2.50 % | 0.054 % |

Reading it:
- With the alignment fixed, the earlier scores hold (grey 1.28 at +1.1; colour II 4.0 to 4.1). So the reviewer's alignment worry changed nothing here.
- **At the brightness that matches SilverFast, the editor has about 20 to 100 times more output at white than SilverFast** (grey 0.93% against 0.017%; colour II 5.8% against 0.05%). Exposure alone matches the middle tones but not SilverFast's highlights.
- Colour II's overview and crop: the yellow petals are the clipped area. SilverFast keeps petal texture; the editor at +0.7 already loses much of it in the crop and at +1.0 to +1.2 the petals are mostly white in the red and green channels. At exposure 0 the petals still show texture.
- **Colour I gets clearly worse with any lift** (dE 10.18 to 13.84, L\* +9.7). Its alignment is poor (lightness correlation 0.927 against 0.98 for the others), so its scores are less certain.
- The magenta strip along the top of every overview panel is the film border at white, not the picture.

**What this suggests (for Ste and the reviewer, not decided):** a plain +1.1 lift matches the mid-tones on two frames but gives up highlight detail SilverFast keeps and makes the third frame worse. That points toward option B (a curve with a softer shoulder) rather than A as the final answer, with A as a quick stand-in only. The sheet is for Ste's eye first.

## Task 17 step 4: the Google Drive round trip (4 December, Mac half)

A converted raw negative (`1_26_7_KodakPro100_1(Raw).tif`, a copy, with its Auto export) came back through the Drive website as `DriveRoundTrip_II-20261204T100915Z-1-001.zip`, and Billy checked it on the Mac at `17bbffa` (release build rebuilt). **Passes.**
- The zip tests clean. The raw scan's blake3 whole-file hash and its sample hash both equal the ones stored in the edits file (`2d0a43b1...`, `70a9343c...`), and its length (125,634,544) matches: the scan is byte-identical to the one the edits were saved against.
- The edits file is format 4, save_count 10, with the conversion (colour negative, trim top 27 px) and its `.bak` (save_count 6) from the same lineage.
- The Auto export is 4690 x 3076 (the raw's height less the 27 px trim), 16-bit, Adobe RGB profile.
- Opened in the app on a copy: the conversion, "Film base: from the border" and the trim arrived; no "this scan has changed" and no read-only notice in the top bar; the edits files did not show in the file list. Afterwards only `scan_modified_ms` (now the Mac copy's time) and `save_count` (+1, to 11) changed; the new `.bak` equals the pre-open edits file field for field; neither TIFF was written (SHA-256 unchanged).
- Not looked at: the notices menu. The zip's file times are 8 hours off the stored scan time (the zip's own time stamp); it had no effect.

## Task 16 step 2b: fit view against full size (6 December, PC)

New spike subcommand `silverfast-benchmark levels <raw scan>`: Auto runs once on the full scan; the picture is then drawn from each reduced level (1 to 4) and from level 0, all made the size of the smallest level's long edge (`render_preview`, sRGB), and compared as ΔE 2000 (mean, 95th percentile). Where rounding leaves the two a pixel apart, the common top-left part is compared. 14 new raw scans in `samples/NewSamples` (Kodak Pro 100 rolls 1_26_6 and 1_26_7, Azure, Purple).

| Level drawn from | Mean ΔE, average over 14 | Mean ΔE, worst | 95th percentile, average | 95th percentile, worst |
|---|---|---|---|---|
| 1 (about half size) | 1.54 | 4.26 | 3.23 | 7.54 |
| 2 | 2.52 | 5.71 | 5.43 | 10.03 |
| 3 | 3.03 | 6.26 | 6.56 | 11.02 |
| 4 (smallest: the stored preview) | 3.38 | 7.02 | 7.36 | 12.72 |

The worst frames are `1_26_7_KodakPro100_Raw_5` (mean 4.26 at level 1 to 7.02 at level 4) and `_Raw_6` (2.84 to 5.63). The best frames stay under 1 at level 1 and about 1 to 2 at level 4. The difference grows steadily as the level gets smaller, so part of it is plain resampling of fine detail, but this was not separated from any real difference in the conversion. **Not judged here:** whether these sizes matter on screen. Per the plan, a large difference on textured scenes goes to Ste with pictures before the constants settle; no pictures made yet. Nothing in the engine changed.

**Step 2b, the blue shift (6 December, PC; added after looking at pictures).** `levels` now also prints the signed mean difference (reduced level minus level 0, middle of the picture, 5% border off) in 8-bit R, G, B and in L\*, a\*, b\*, and with an output folder writes `<scan>-levels.png` (level 0 | level 1 | smallest level | difference x4, each shown 3x larger). The pictures are not in the repository (6 MB each); remake with `silverfast-benchmark levels <raw scan> <out dir>`. Looked at two frames:
- `1_26_6_KodakPro100_Raw_2` (daisies, dE 1.1 at level 4): the three pictures look the same; the difference is faint edge halos. Blue -0.7 (level 1) to -1.7 (level 4) of 255.
- `1_26_7_KodakPro100_Raw_5` (crowd and trees, dE 7.0 at level 4): the three look the same side by side, but the difference picture has a blue tint over the whole frame, flat sky included. Measured: blue **-16** (level 1), **-23** (level 2), **-26** (level 4) of 255; green -1.8 to -4.1; red about 0; L\* -0.8 to -1.6; b\* **+8.1 to +12.2**. So most of that frame's dE is a steady blue shift (reduced levels yellower), already there at level 1, not edge detail. `_Raw_6` was not looked at. Cause **not verified**: the reduced levels are averaged before the conversion and level 0 is converted then shrunk; the conversion is non-linear, so the orders differ, perhaps most where the blue channel is dense. Untested. Nothing in the engine changed.

## Task 16: the 10 new Kodak pairs, Auto alone and Auto with start exposure +1.1 (6 December, PC)

`run <silverfast.tif> <raw scan> <out>` on the 10 same-size pairs in `samples/NewSamples` (`1_26_6_KodakPro100_1` to `_4`, `1_26_7_KodakPro100_1` to `_6`; `1_26_6_KodakPro100_5`/`_6`, the Azure pair and the Purple pair differ in size or format and were **not run**). Second run with `SF_EXPOSURE=1.1`. dL, da, db are editor minus SilverFast (L\* negative = editor darker). corr is the alignment correlation.

| Pair | Auto: mean dE / 95th | dL | da | db | corr | +1.1: mean dE / 95th | dL | da | db | corr |
|---|---|---|---|---|---|---|---|---|---|---|
| 6_1 | 13.22 / 20.58 | -12.14 | +2.49 | -3.17 | 0.981 | 7.87 / 15.31 | +1.13 | +2.33 | -4.44 | 0.986 |
| 6_2 | 22.62 / 30.35 | -24.64 | -2.82 | +8.25 | 0.946 | 12.89 / 18.20 | -9.80 | -4.38 | +11.09 | 0.974 |
| 6_3 | 24.16 / 31.50 | -25.99 | -1.24 | +6.77 | 0.937 | 13.28 / 18.69 | -11.30 | -2.19 | +9.64 | 0.967 |
| 6_4 | 22.80 / 30.24 | -25.60 | -1.13 | +6.59 | 0.944 | 12.25 / 17.15 | -10.27 | -2.44 | +9.70 | 0.970 |
| 7_1 | 13.18 / 19.89 | -6.35 | +5.15 | +11.85 | 0.970 | 15.78 / 21.94 | +11.49 | +3.68 | +16.74 | 0.972 |
| 7_2 | 13.91 / 23.71 | -10.47 | -3.94 | +12.03 | 0.956 | 14.01 / 25.07 | +8.67 | -5.93 | +18.17 | 0.968 |
| 7_3 | 20.77 / 34.30 | +11.54 | -9.91 | +18.89 | 0.910 | 32.14 / 47.07 | +31.57 | -11.94 | +23.61 | 0.878 |
| 7_4 | 12.53 / 22.02 | -4.65 | -0.53 | +14.20 | 0.958 | 17.53 / 27.08 | +12.50 | -2.24 | +19.76 | 0.960 |
| 7_5 | 16.05 / 27.90 | -4.60 | -5.51 | +16.12 | 0.939 | 20.50 / 32.47 | +11.64 | -7.10 | +22.01 | 0.944 |
| 7_6 | 10.38 / 19.41 | -5.85 | +3.55 | -3.86 | 0.968 | 11.02 / 19.60 | +7.07 | +4.84 | -4.81 | 0.970 |

Averages over the 10: Auto mean dE 16.96, dL -10.88; +1.1 mean dE 15.73, dL +5.27. **The average hides a split by roll:**
- **Roll 1_26_6:** Auto is 12 to 26 L\* too dark; +1.1 helps a lot (mean dE 13 to 24 down to 8 to 13), still about 10 L\* dark on three of four.
- **Roll 1_26_7:** Auto is only 5 to 12 L\* dark (7_3 is 11.5 too bright); +1.1 overshoots by 7 to 32 L\* and makes the dE **worse** on all six.
- **Roll 1_26_7 also has a colour cast:** editor b\* is +12 to +19 yellower than SilverFast on five of six frames (Auto alone), and +1.1 makes it more so. Roll 1_26_6 is +7 to +8 on b\* on three frames and -3 on 6_1.
- Alignment is weaker than on the earlier frames (corr 0.88 to 0.98); 7_3 at +1.1 is lowest, 0.878, so its numbers are the least trustworthy. Per-pair alignment scale and shift are in the tool's `compare.txt`, not copied here.
- Not judged: why the two rolls differ (exposure on the roll, scene, development, the scan), and whether SilverFast's own settings differed between them. **No single start exposure fits both rolls.** Ste to look at the pictures and decide. The reviewer's request (about 18 frames, 12 + 6 held out, look at highlight clipping) is not yet met: 10 pairs, one stock, two rolls.

## Task 13 hand check on the PC (6 December; release build at `8185335`, code as at `c2f1268`; Claude drove the window with Ste's hands-off, on copies of scans)

Copies: two colour raw negatives (`1_26_6_KodakPro100_Raw_2` as roll A and `_Raw_3` as roll B), the grey `64_Bit_HDRi_RAW BlackandWhite.tif`, and the positive `35mm-colour/Few.tif`. Presets read back from `Documents\PhotoEditor\Presets` and the hidden `.pedit` sidecars.

**Pass:**
1. Save settings on a raw negative: Negative conversion and Film base unticked, the five tone groups ticked. On the positive neither of the two is offered.
2. A preset saved with only tone groups is written as **format 1**; applying it back gives no error bar. A preset with the conversion group is **format 2**.
3. Film stock (Negative conversion only, saved from roll A) applied to roll B: black and white points, balances, exposure and contrast become the stock's (identical to the digit in the sidecar); roll B's own base stays (`Estimated`), trim stays null. The saved stock holds no base and no trim.
4. Film base: a base saved from `Border` applied to roll B gives "Film base: from a preset" and the notice goes. A base saved as `Estimated` applied to roll A stays "Film base: estimated" and the notice stays.
5. Colour stock applied to the grey negative: nothing changes (Undo greyed) and the bar says "The film stock or film base was left out: it fits only a raw negative of the same kind (colour or black-and-white)." On the positive the bar says "...this photo isn't a raw negative."
6. Copy from previous photo (roll B, previous roll A): one tick, "Negative conversion (with film base)", plus the five tone groups, all ticked. After Copy, roll B holds roll A's conversion including its `Estimated` base and the notice returns. With roll A's conversion switched off, copying switches roll B's off.
7. With only Auto's conversion on roll A, Copy from previous is greyed ("No other photo has been edited yet"); after presets were applied to roll B it becomes available.

**Not driven (covered by tests only):** the trim being left out of Copy (no trim was set on the previous photo); Auto-again that changes the conversion counting as an edit. No failures found. My four test presets were deleted afterwards; the three that were there before (PC colour only, Test 1, TestC) were left.

**Closed on Ste's word (6 December):** the Task 11 hand check (conversion eyedroppers) and the PC half of the Google Drive round trip (Task 17 step 4) have both been passed. Reported by Ste; I did not see either run, and no figures are recorded here.
