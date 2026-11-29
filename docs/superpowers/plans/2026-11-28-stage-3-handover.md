# Handover: stage 3 build (negative conversion)

Read this first on either machine. Started 28 November 2026 with Task 1, on branch `stage-3-negative-conversion` (from `main` at `38d00c4`, code `71d216e`). The plan is `docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md` (at `707dcd3`). The stage 2 handover (`2026-11-14-stage-2-handover.md`) is kept: its decisions 1 to 198, its keyboard shortcuts table and its "Rules for later tasks" still stand, and so do stage 1's decisions 31 to 36, decision 36 above all: **export deletes nothing by name except its own `create_new` temporary file.** This handover carries decisions from 199.

> **WARNING (review item C13): from Task 2 on, this build saves edits files as format 4.** Format 4 opens **read-only on `main` and on the PC** (an older build refuses it as too new) until the PC is on this branch. **Hand checks, and the Google Drive round trip, must use copies of scans, never Ste's real ones.** Before Task 2 nothing here changes the file format.

## Where things stand

- **Stage 2 is merged into `main`** (`c7e8b63`, 28 November; outside final review 9/10, approved, no conditions). The hidden edits files (decision 198) were merged after it at `71d216e`. Both are in this branch's base.
- **Stage 3 plan:** at `707dcd3` on this branch. Outside plan review 8/10, targeted revisions S3-P1 to S3-P8; outside recheck **9/10, building can start** (R1 to R3, M1 and M2 folded in with the in-house IH2 findings). Answers: `docs/Reviews/2026-11-28-response-to-stage-3-plan-review.md` and `...-response-to-stage-3-plan-recheck.md` (each with a `-PLAIN`).
- **Task 1 (the Mac speed follow-up) is closed** (28 November, decision 199): measured, nothing changed in the code. **Task 2 (edits files format 4) is done** (28 November, decisions 200, 202, 203; code `8173338`, `e9c7009`, `9e9a842`): from here on this build saves format 4 (the warning above now applies). **Task 3 (Redscale and Cross-processed) is done** (28 November; code `cae409b`, `0dc2484`). **Task 4 (the conversion maths) is done** (29 November; code `c7ce2b3`, `e67189a`). **Task 5 is under way** (29 November): Step 0 done on the Mac (`afd79e1`); PC step 34 done (`2b61dda`; Windows table identical to the Mac's), so Task 5's code can be pushed. Tasks 6 to 17 are not started. The next independent review is the engine milestone at the end of Task 9.
- **Last known test counts:** Mac **1092 passed, 0 failed, 10 ignored** on `main` at `71d216e`. PC **1075 passed, 0 failed, 4 ignored** on the `hidden-edits-files` branch before it merged (the PC's last full run; stage 2's merge point was 1067/0/4 at `b810dda`). The PC has not rerun on `main` since; the merge added no code beyond that branch, so 1075/0/4 is expected there (worked out, not run). A line for each task's counts is added here as tasks finish.
  - After Task 2: Mac **1121 passed, 0 failed, 10 ignored** at `9e9a842`. PC **1103 passed, 0 failed, 4 ignored** at `2309cdb` (code as at `9e9a842`; PC step 33).
  - After Task 3: Mac **1130 passed, 0 failed, 10 ignored** at `0dc2484`. PC not rerun (no PC step for Task 3; the next is at the Task 9 milestone).
  - After Task 4: Mac **1142 passed, 0 failed, 11 ignored** at `e67189a` (the new ignored test is the release timing `the_plan_is_quick_to_build`, run by hand: passes, under 10 ms).

| Task | State |
|---|---|
| 1 Mac speed follow-up | **Closed, decision 199.** Handover `d770642`; profile and block sizes `41c50a6` (results file); no code change |
| 2 Edits files format 4 | **Done, decisions 200, 202, 203.** `8173338` (format 4), `e9c7009` (tests tightened), `9e9a842` (two fixes from the code check). Plan check: no code faults. Code check: approved. Mac 1121/0/10 |
| 3 Redscale and Cross-processed | **Done.** `cae409b` (the ticks: folder default, folder memory, panel, badge), `0dc2484` (a drawn-panel test; badge and `colour_intended` kept in step). One Opus check: approved, three minor points, two taken. Mac 1130/0/10 |
| 4 The conversion maths | **Done.** `c7ce2b3` (reference, plan, `matrix_of`), `e67189a` (tests tightened from the check). One Opus check: maths and rounding approved (eight hand cases recomputed independently, all match); tests tightened. Mac 1142/0/11 |
| 5 to 17 | Not started |

## Decisions

Numbering continues from the stage 2 handover's 198.

- **199** (28 November, Task 1, Ste's choice): **the Mac speed follow-up stops at measurement; no code changes.** The profile (`sample`, see the departure below; full figures in `2026-11-28-stage-3-results.md`) puts the Lots five-tool drag's CPU in arithmetic, mostly `pow`: saturation/vibrance 34.0%, Levels 31.7%, balance + encode 15.6%, Curves 7.0%, colour transform and 8-bit quantising 4.8%. The drag is paced at two 60 Hz frames per edit (p50 33.3 ms, p90 about 35, p99 about 83), so 28.6 against 30 is a millisecond or two of slip on some edits, not a shortage of CPU (`--no-histogram` frees a core and changes nothing). Row block sizes 32, 128 and 256 gave identical tiles (blake3 over every fit-view tile) and no gain; **64 stays**. The letter's cache of the encoded Levels input (Step 4) would remove at most the balance + encode share, and only on Levels-only steps, so it was judged unlikely to reach 30 and **was not built**, as the time box allows; Steps 4 and 5 are not done. 28.6 stays accepted (decision 164). Consequence for later tasks: the cache tests the plan has Tasks 5 and 6 extend (`a_change_before_levels_drops_the_reused_input`) do not exist and are not added; `EditDoc::before_levels_key()` is not introduced by Task 1. If a later stage wants this speed, the larger shares are saturation/vibrance and Levels' `pow`, judged by p50/p90/p99 edit times, not edits a second.

- **200** (28 November, Task 2): **format 4 gives formats 2 and 3 no frozen shapes of their own in `migrate`.** Format 4 only *adds* fields (`conversion`, `geometry.trim`, `film.redscale`, `film.cross_processed`), each with a default, and `read_older` resets all four for formats 1 to 3 (the tone reset moved inside arms 1 and 2, so a format 3 file keeps its tone). So reading format 3 through the current shape is safe. The frozen-shapes rule applies again whenever a format changes or removes an existing field. Consequence, accepted by both checks: a format 3 file holding a *wrongly typed* value under one of the new names (`"conversion": 5`) is damaged rather than reset; a real stage 2 file never holds these names. Values of the right type, valid or not, are reset before any check (test `invalid_new_fields_in_a_format_3_file_are_reset_before_any_check`).
- **202** (28 November, Task 2, from the code check): **a newer conversion recipe is found before the full read.** `has_newer_recipe` (`format.rs`) reads only each version's `doc.conversion.recipe`, as `format_version` is read first, so a file from a newer build that this build cannot fully parse (a new `BaseFrom`, a recipe above 255, a changed type) is still "made by a newer version" (read-only), never damaged, and never replaced by its `.bak`. Recipe 0 stays damaged.
- **203** (28 November, Task 2, from the code check; a departure from the plan's "exactly"): **the reach is read with a margin of `REACH_SLACK` = 1e-12.** `validate` accepts a white up to `reachable_density + 1e-12`; `make_valid` still caps strictly at the reach. Reason: `log10` comes from each system's maths library (macOS, Windows MSVC), not guaranteed to agree to the last bit, so a white capped at the reach on the Mac could read as past it on the PC and the file be called damaged after a Drive round trip. 1e-12 is far below the 0.001 read grid, so the reviewer's R1 case (4e-4 past the reach) is still refused. **Task 4 must work out `lo`, `hi` and the reach through `Conversion::effective_ends` and `Conversion::reachable_density`**, the one place they are computed.

**Reserved by the plan, not yet made:**

- **201** Task 5: the notice when a scan is marked "Raw negative" by hand but lacks SilverFast's raw markers (allowed, with a top-bar notice; see Task 5).

**Task 2 records (28 November).**

- **The fixture** `crates/pe-sidecar/tests/data/format3_stage2.pedit` was written by the stage 2 code: a throwaway test in a worktree of `main` at `71d216e`, for the scan `pe_testkit::hdri_raw(160, 128)`, with that scan's real fingerprint and whole-file hash, lineage `0123456789abcdef0123456789abcdef`, save count 7, two versions both with tone set (Levels, Curves points, saturation), the first current; version 1 has Souped ticked. How it was made is also in the comment in `crates/pe-sidecar/tests/format4.rs`. The worktree was removed; nothing was committed on `main`.
- **The older build's refusal, seen** (review item C13): in a worktree of `main` at `71d216e` (format 3), a format 4 file written by this build gave `Err(TooNew)` from both `load_main_only` and `load`: "These edits were made by a newer version of PhotoEditor. Update the app to open them." In that code `TooNew` becomes `Found::TooNew`, then `Chosen::NewerApp`, the read-only path (read in the code; the stage 2 app itself was not run).
- **Read grid:** the base's bounds are compared on the 1e-4 grid, black ≥ 0 and the span on the 1e-3 grid (as Tone's `grid_steps`), the other fields' ranges exactly, as Tone does. `highlights` has no range of its own beyond the span and the reach (the reach can be about 5.1).
- **For later tasks:**
  - **Task 6** must fit the trim of **every version** (and what the undo history holds) when edits are kept for a scan of another size, on the KeepEdits, carried-over and orphan paths, with a test: today a kept trim that no longer fits makes every save fail ("not in a state that can be saved"). Nothing can set a trim before Task 12, so this cannot happen yet.
  - **Task 14:** `before_after.rs`'s `before_doc` now takes `..Default::default()`, so the before picture has no conversion. Call C12 says before keeps the conversion; Task 14's `before_keeps_the_conversion` changes it.
  - ~~Task 3: `classify` takes the ticks from the folder memory~~ done in Task 3.

**Task 3 records (28 November).**

- The Film Setup panel shows three ticks side by side: **Souped** (was "Souped film", shortened to fit), **Redscale**, **Cross-processed**; any combination. `FilmSetupChange::Souped(bool)` is now `FilmSetupChange::Tick(Tick, bool)`, from one `TICKS` table. Still one undo step per click, through `apply_edit`.
- The top-bar badge `colour_kept_text` ("Souped, redscaled and cross-processed: colour kept as shot, no automatic correction") replaces the Souped badge; it shows beside a profile notice (`photo_badges`). `SOUPED_TEXT` is gone.
- The folder memory stores the two new ticks with no format change (`FilmSetup` is `#[serde(default)]`, no `deny_unknown_fields`): older memories read with them off, and the stage 2 build ignores them. If the stage 2 build re-writes a memory written by this build, it drops the two ticks; the folder memory is per machine and not synced, so this matters only with both builds on one machine. Accepted.
- **For Ste at Task 10 or 15:** on black-and-white film, a souped tick shows "Souped: colour kept as shot, …", which reads oddly. It is the plan's wording; ask whether black-and-white wants other words.
- Not taken (minor): a test reading this build's folder memory through a copy of stage 2's exact types; the serde rule it relies on is tested.
- `pe-testkit` is now a dev-dependency of `pe-sidecar` (tests only; nothing new in the app).

**Task 4 records (29 November).**

- **Departure from the plan's numbers: the dust-speck resize bounds.** The plan asked that a speck resized by Lanczos stay within `[−0.05, 2.1] × 2^exposure`. The check showed −0.05 cannot hold in general: Lanczos-3 at 2:1 has a most-negative weight of −0.0667, so any one-pixel speck of height h dips 0.0667·h below its neighbours (on clear film, about −0.136). This is the filter, not the conversion, and a white speck in stage 2 does the same. The bound is now **[−0.15, 2.1] × 2^exposure** (−0.0102 − 0.0667 × 2.0102 ≈ −0.144), tested on a mid-grey (code 6554) and a clear-film (code 65535) background at exposures −3, 0, +3. **With tone set**, tone output is 0..1, so the bound is **[−0.07, 1.07]**, not scaled by exposure. Pixels beyond the filter's reach are still exactly those of the row without the speck, so the plan's "no white block" holds; its "no dark ring" was overstated (a ring of at most a fifteenth of the speck's height, inside the filter's reach). Task 5's export and preview speck tests should use the same bounds.
- `ConversionTrace` has one field more than the plan lists: `l`, the f64 positive value before the matrix.
- **For Task 5:** `ConversionPlan::new` returns `None` only when the conversion is off or the channel count is not 1 or 3; "on but `None`" can't happen for a raw negative. The Adobe-to-working matrix is made once per process.
- **For Task 9's memory count:** `LOG_V` is a permanent 512 KiB per process, outside each plan's 1.5 MiB.
- `matrix_of` accepts a profile only if mixed probes match the matrix to 1e-5 (measured error on linear Adobe RGB: 6.7e-8).

**Departure from the plan text (28 November, Task 1, Step 2).** The plan says to profile with Instruments (`xctrace record --template 'Time Profiler'`). Instruments and `xctrace` need the full Xcode, which is **not installed on the Mac** (only the Command Line Tools). Step 2 uses macOS's built-in **`sample`** profiler instead: the same kind of statistical stack sampling, run against the release build of `redraw_bench` (built with debug symbols, `CARGO_PROFILE_RELEASE_DEBUG=true`, as the plan says). Everything else in Task 1 is unchanged: measure first, change nothing until the measurement says where the time goes, time-boxed. Recorded as a departure, not a numbered decision.

**Ste's decisions of 28 November** (made after the reviews; detail in the plan's "Calls for Ste" and the response documents):

1. **Calls C1 to C18: all as recommended** (taking the recommendations of the two reviews). In short: temperature and tint stay in Colour Balance (C1); the converted positive is taken as linear Adobe RGB colours (C2); a print-like curve with contrast pivoting at the middle density (C3); Auto's black and white points from the 0.1 % and 99.9 % density points less a 2 % margin (C4); the trim set by hand only (C5); souped, redscaled or cross-processed film starts from the roll setting Ste stored on purpose, else plain defaults (C6); three conversion eyedroppers (C7); where the film base came from is stored (C8); "Working out the conversion…" while Auto works (C9); Auto's result is the starting point and edits wait while it works (C10); pressing Auto again keeps exposure, contrast and balances (C11); before/after keeps the conversion (C12); two kinds of preset, film stock and film base (C13 of the calls table); a not-yet-converted raw negative shows as the negative in the strip (C14); the slider ranges (C15); old edits on a raw negative are kept when it is first converted (C16); opening a raw negative saves Auto's result in its edits file (C17); a preset with no conversion or film-base group is written in the old format, so the PC's stage 2 build still reads it (C18).
2. **Auto does colour only; the trim is set by hand** (as Ste uses SilverFast today). Design 7 is amended (spec sections 4.2, 7). Auto still finds the film border internally to read the base, but never stores a trim.
3. **Long scans are in scope:** a strip of three 6 x 6 frames (the 120 holder's length) and a six-frame 35 mm strip, for double exposures and extended frames. Both are generated and measured (Tasks 7, 9, 17); a three-frame strip's peak memory stays under 2.5 GB.

## Open items

Carried over from the stage 2 handover's Open items (only those still open) and the plan's "Open items from stage 2" table:

- ~~The Mac speed follow-up~~ **Closed** (decision 199): measured; no code change; 28.6 stays accepted. The numbers answer the outside reviewer's letter at the Task 9 milestone review.
- **Redscale and Cross-processed ticks** in Film Setup (design amended 27 November, not built): Tasks 2 and 3.
- **A bare file name at start-up** (`pe-app "x.tif"`): the strip never appears. Made absolute with `std::path::absolute` in Task 8 (test `a_relative_start_path_still_lists_the_folder`).
- **Decision 103's Levels comparison files are not in the repository** (Curves' are, in `spikes/photoshop-curves`). Stays open; not in this plan.
- **`stage-2-faster-powers`** (decisions 196, 197) is kept for a later stage; its approximation failed near a black point. Not in this plan.
- **Ste's stage 3 scans** are to be copied to both machines by hand (`samples/` is not in git): the same frame as an 8-bit SilverFast scan and a 64 Bit HDRi RAW (the benchmark pair), a black-and-white 16-bit HDR RAW, a souped RAW, a cross-processed scan (any kind for now), **a 120 RAW three-frame strip**, and two or three other scenes. Tasks 15, 16 and 17 wait for them; everything before Task 15 runs on generated negatives and the one 35 mm raw sample.
- **CI** runs only when asked, and only on Windows.
- **Format 4 during the build** (the warning at the top): hand checks and the Drive round trip use copies, until the PC is on this branch.
- **Not carried:** the stage 2 loose ends are all closed; the stage 1 Tasks 5 and 6 read was already done (round 5). Nothing in stage 3 adds a delete.

## On the PC

**Nothing to do for Tasks 1 and 2.** Both are Mac-only so far. The PC stays on `main`, up to date (`git pull`), and keeps working as before: its stage 2 build opens every file this build has not yet touched.

When told, the PC runs `git fetch` and checks out `stage-3-negative-conversion`.

**PC step 33 (Ste, 28 November: now): switch to this branch and run the gates.**
1. Close the app. `git fetch`, `git checkout stage-3-negative-conversion`, `git pull`.
2. fmt, clippy (`-D warnings`), licences, `cargo test --workspace --no-fail-fast`. Expected: no failures; the Mac had 1121/0/10 after Task 2, and the PC usually runs a little fewer and ignores 4. Record the PC's counts (passed/failed/ignored) here and in the results file as "PC step 33", with the commit.
3. `git diff --exit-code crates/pe-engine/tests/golden/` gives no output.
4. From now on the PC saves edits files as format 4, which `main` opens read-only. Keep using copies of scans for hand checks until the stage is merged.

**Done on the PC (28 November), at `2309cdb`** (code as at `9e9a842`). fmt, clippy (`-D warnings`) and licences pass. `cargo test --workspace --no-fail-fast`: **1103 passed, 0 failed, 4 ignored**, first run. That is the PC's 1075 plus 28, which is the number of `#[test]` functions Tasks 1 and 2 added (none of them Unix-only or ignored); the Mac's gain was 29. `git diff --exit-code crates/pe-engine/tests/golden/` gives no output. The PC is now on this branch and saves format 4.

**PC step 34 (Task 5, Step 0; before Task 5's code is pushed): record the stage 2 output hashes on the PC.** Task 5 proves that nothing changes for a scan that is not a raw negative by comparing against hashes of every output (display tiles at every level on both screen paths, 16- and 8-bit exports, the three histograms, the stored preview) made by the **stage 2 code**. The recorder is one test file on branch `stage-2-baseline-hashes` (`df87631`, cut from `71d216e`; not for merging). The Mac's table is `crates/pe-engine/tests/data/stage2_hashes_macos.txt` (309 lines; dev and release identical).
1. Close the app. In the PhotoEditor folder: `git fetch`, then `git worktree add ..\PhotoEditor-stage2-baseline origin/stage-2-baseline-hashes` (a separate folder; the main folder stays on the stage 3 branch).
2. In `..\PhotoEditor-stage2-baseline`, run the recorder twice, dev then release, each writing its own file (PowerShell): `$env:PE_STAGE2_HASHES_OUT="$PWD\..\hashes_dev.txt"; cargo test -p pe-engine --test stage2_hashes`, then `$env:PE_STAGE2_HASHES_OUT="$PWD\..\hashes_release.txt"; cargo test --release -p pe-engine --test stage2_hashes`, then `Remove-Item Env:PE_STAGE2_HASHES_OUT`.
3. Compare the two files ignoring `#` lines. They should be identical. If they differ, stop and write down which labels differ; do not go on.
4. Back in the main folder, on `stage-3-negative-conversion`, `git pull`, then copy `hashes_release.txt` to `crates/pe-engine/tests/data/stage2_hashes_windows.txt`, and change its header's second line to say `os: windows; the dev and release test profiles gave identical lines`. Commit `test(engine): stage 2 output hashes on Windows, recorded from the stage 2 code`, push.
5. Remove the worktree: `git worktree remove ..\PhotoEditor-stage2-baseline`. Record here "Done on the PC" with the commit and the line count (the Mac had 309; the PC should have the same number, the hashes may differ).

**Done on the PC (29 November), at `2b61dda`.** Worktree at `df87631`. Dev and release each recorded once (`1 passed` each, about 10 s). Ignoring `#` lines, dev and release are identical: **309 lines**. They are also **identical to `stage2_hashes_macos.txt`** (no label differs). Header line 2 set as asked; line 1 is as the recorder wrote it (without the Mac file's "(branch stage-2-baseline-hashes)"). The file was committed with LF endings (git warns it becomes CRLF in the PC's working copy, as the Mac table already is here), so a Task 5 reader should tolerate either line ending. Worktree removed; the two temporary files deleted. Task 5's code can be pushed.

Any failure: stop and write it down here; do not fix on the PC. Steps are added here as tasks need them (the four gates, the golden checks, and the laptop's speed numbers at the milestones: the end of Task 9, then the build's end). **Until the PC is on this branch, format 4 files from the Mac open read-only there** (see the warning).

## Keyboard shortcuts

Unchanged so far: see the stage 2 handover's table. Task 14 adds any new ones.

## House rules for documents and conversation

- Explain in plain language, short replies, one step at a time. The owner is not an engineer.
- Every technical or review document gets a plain-English companion (`...-PLAIN.md`).
- In documents the engineer is called **Billy**. The first plan review is "in-house"; the outside reviews are "independent".
- Pushing: Ste's standing OK covers each finished, checked step on `stage-3-negative-conversion` (gates passed, the step's check done), and docs. Merging into `main` needs his say-so after he accepts the stage.
