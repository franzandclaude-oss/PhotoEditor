# Handover: stage 3 build (negative conversion)

Read this first on either machine. Started 28 November 2026 with Task 1, on branch `stage-3-negative-conversion` (from `main` at `38d00c4`, code `71d216e`). The plan is `docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md` (at `707dcd3`). The stage 2 handover (`2026-11-14-stage-2-handover.md`) is kept: its decisions 1 to 198, its keyboard shortcuts table and its "Rules for later tasks" still stand, and so do stage 1's decisions 31 to 36, decision 36 above all: **export deletes nothing by name except its own `create_new` temporary file.** This handover carries decisions from 199.

> **WARNING (review item C13): from Task 2 on, this build saves edits files as format 4.** Format 4 opens **read-only on `main` and on the PC** (an older build refuses it as too new) until the PC is on this branch. **Hand checks, and the Google Drive round trip, must use copies of scans, never Ste's real ones.** Before Task 2 nothing here changes the file format.

## Where things stand

- **Stage 2 is merged into `main`** (`c7e8b63`, 28 November; outside final review 9/10, approved, no conditions). The hidden edits files (decision 198) were merged after it at `71d216e`. Both are in this branch's base.
- **Stage 3 plan:** at `707dcd3` on this branch. Outside plan review 8/10, targeted revisions S3-P1 to S3-P8; outside recheck **9/10, building can start** (R1 to R3, M1 and M2 folded in with the in-house IH2 findings). Answers: `docs/Reviews/2026-11-28-response-to-stage-3-plan-review.md` and `...-response-to-stage-3-plan-recheck.md` (each with a `-PLAIN`).
- **Task 1 (the Mac speed follow-up) is closed** (28 November, decision 199): measured, nothing changed in the code. Task 2 is next. Tasks 2 to 17 are not started. The next independent review is the engine milestone at the end of Task 9.
- **Last known test counts:** Mac **1092 passed, 0 failed, 10 ignored** on `main` at `71d216e`. PC **1075 passed, 0 failed, 4 ignored** on the `hidden-edits-files` branch before it merged (the PC's last full run; stage 2's merge point was 1067/0/4 at `b810dda`). The PC has not rerun on `main` since; the merge added no code beyond that branch, so 1075/0/4 is expected there (worked out, not run). A line for each task's counts is added here as tasks finish.

| Task | State |
|---|---|
| 1 Mac speed follow-up | **Closed, decision 199.** Handover `d770642`; profile and block sizes `41c50a6` (results file); no code change |
| 2 to 17 | Not started |

## Decisions

Numbering continues from the stage 2 handover's 198.

- **199** (28 November, Task 1, Ste's choice): **the Mac speed follow-up stops at measurement; no code changes.** The profile (`sample`, see the departure below; full figures in `2026-11-28-stage-3-results.md`) puts the Lots five-tool drag's CPU in arithmetic, mostly `pow`: saturation/vibrance 34.0%, Levels 31.7%, balance + encode 15.6%, Curves 7.0%, colour transform and 8-bit quantising 4.8%. The drag is paced at two 60 Hz frames per edit (p50 33.3 ms, p90 about 35, p99 about 83), so 28.6 against 30 is a millisecond or two of slip on some edits, not a shortage of CPU (`--no-histogram` frees a core and changes nothing). Row block sizes 32, 128 and 256 gave identical tiles (blake3 over every fit-view tile) and no gain; **64 stays**. The letter's cache of the encoded Levels input (Step 4) would remove at most the balance + encode share, and only on Levels-only steps, so it was judged unlikely to reach 30 and **was not built**, as the time box allows; Steps 4 and 5 are not done. 28.6 stays accepted (decision 164). Consequence for later tasks: the cache tests the plan has Tasks 5 and 6 extend (`a_change_before_levels_drops_the_reused_input`) do not exist and are not added; `EditDoc::before_levels_key()` is not introduced by Task 1. If a later stage wants this speed, the larger shares are saturation/vibrance and Levels' `pow`, judged by p50/p90/p99 edit times, not edits a second.

**Reserved by the plan, not yet made:**

- **200** Task 2: format 4 gives formats 2 and 3 no frozen shapes of their own in `migrate` (the plan's reasoning is in Task 2, Step 4).
- **201** Task 5: the notice when a scan is marked "Raw negative" by hand but lacks SilverFast's raw markers (allowed, with a top-bar notice; see Task 5).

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

**Nothing to do for Task 1.** It is Mac-only work (profiling and a speed change on the Mac). The PC stays on `main`, up to date (`git pull`), and keeps working as before: its stage 2 build opens every file this build has not yet touched.

When told, the PC runs `git fetch` and checks out `stage-3-negative-conversion`. Steps are added here as tasks need them (the four gates, the golden checks, and the laptop's speed numbers at the milestones: the end of Task 9, then the build's end). **Until the PC is on this branch, format 4 files from the Mac open read-only there** (see the warning).

## Keyboard shortcuts

Unchanged so far: see the stage 2 handover's table. Task 14 adds any new ones.

## House rules for documents and conversation

- Explain in plain language, short replies, one step at a time. The owner is not an engineer.
- Every technical or review document gets a plain-English companion (`...-PLAIN.md`).
- In documents the engineer is called **Billy**. The first plan review is "in-house"; the outside reviews are "independent".
- Pushing: Ste's standing OK covers each finished, checked step on `stage-3-negative-conversion` (gates passed, the step's check done), and docs. Merging into `main` needs his say-so after he accepts the stage.
