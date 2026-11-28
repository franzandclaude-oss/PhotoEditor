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
