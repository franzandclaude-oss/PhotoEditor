# PhotoEditor: independent review at the stage 2 first milestone (brief)

**Snapshot:** `PhotoEditor-stage-2-milestone.zip`. The archive comment gives the commit on branch `stage-2-tone-colour`. The code is as at `fd357bc`; the commits after it add documents only (the PC's milestone results and this brief).

**Previous rounds:** you reviewed the stage 2 plan (`PhotoEditor-stage-2-plan-review.md`, 7/10, revise) and re-checked it (`PhotoEditor-stage-2-plan-recheck.md`, 8/10, accept with conditions; building could start). Our responses are beside them in `docs/Reviews/`. No stage 2 code has had an independent review yet.

**What this round is for:** the plan's first milestone, "Levels from end to end", is built: Tasks 1 to 12 of `docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md`. Curves (Tasks 13 and 14) reuse its drag, undo, sample and late-reply machinery. Ste wants an outside view of that foundation **before** Curves is built on it. Building is paused until your report.

## What to review

About 22,000 lines in 56 code commits since the plan (`1121207..fd357bc`). Each task has had our plan-match and code-quality reviews, with their fixes in; every departure from the plan is a numbered decision (1 to 103) in `docs/superpowers/plans/2026-11-14-stage-2-handover.md`. In order of risk, as we judge it:

1. **The tone stage and "one pipeline"** (Tasks 4 to 8; S2-B1, S2-B1-R1, S2-M1; decisions 24 to 46):
   - `crates/pe-engine/src/tone/`: `encode.rs` (the perceptual encoding and its tables), `stage.rs` (the compiled stage, exact f64 encode before Levels and Curves), `levels.rs`, `curve.rs`, `balance.rs`, `colour.rs` and `colour/` (saturation, vibrance, black-and-white, toning), `reference.rs`;
   - that the screen, export, the stored preview, the histogram and samples all go through the same `ToneStage` (`render.rs`, `export.rs`);
   - the identity guarantee: a document with no tone exports and previews byte for byte as stage 1 did (`tests/golden.rs`, the identity hashes in `tests/render.rs`), and the stage 1 golden files are never rewritten;
   - the channel counts after tone: a toned grey scan becomes RGB everywhere; a colour scan turned black-and-white becomes one channel (decision 42 is Ste's choice for "Source").
2. **Late replies, drags and samples** (Tasks 11 and 12; B4, B5, S2-M3, S2-M3-R1; decisions 74 to 101):
   - `crates/pe-app/src/session.rs`, `drag.rs`, `photo_state.rs`, `tools.rs`, and the sample and histogram jobs in `worker.rs`;
   - that no reply or drag step can land on another photo, version or opening, re-apply what was undone, or edit after Esc, a channel change or a tool change; and that an eyedropper click whose sample arrives after the release still makes exactly one edit;
   - a drag as one undo step, including Undo pressed mid-drag (decisions 75, 84, 87).
3. **Redraw while dragging** (Task 9; B1, S2-M2, S2-M2-R1, S2-M5; decisions 47 to 65):
   - `crates/pe-app/src/view/pacing.rs` (the per-frame rule, "softer only when needed"), `viewer.rs`, `gpu_tiles.rs`, the tile dispatch in `worker.rs`;
   - `crates/pe-color/src/fast_display.rs`: the screen-only fast path and its promise of at most one 8-bit step from Little CMS (decision 59 says how that is bounded); exports and previews never use it.
4. **Edits files format 3** (Task 3; R-C2, IH-14 rule; decisions 15 to 23): `crates/pe-sidecar/src/format.rs`, `Tone::make_valid` and `Tone::validate` in `crates/pe-engine/src/tone/mod.rs`. Bounded while read; any value the editor can make is valid on reopening; formats 1 and 2 open and save as 3.
5. **The stage 1 sign-off conditions** (Tasks 1 and 2; decisions 1 to 14): S2-F1 (a replaced file is the one agreed to), S2-F2 (a failed copy says what it left), S2-F3 (out of `.replaced` names), and R6-M1's remainder (the screen-profile fallback is said; a failing tile is tried once per generation). `crates/pe-engine/src/export.rs`, `install.rs`, `crates/pe-app/src/export/window.rs`, `display_profile.rs`, `notices.rs`. **Please say whether each can be closed.**
6. **The histogram and the Levels graph** (Task 10, decision 102): `crates/pe-engine/src/histogram.rs` (binning that agrees exactly with encode and rounding, decision 66), the clipping rule shared with the overlay (decision 67), `Histograms::levels_input`.
7. **The panels** (Tasks 11 and 12): `crates/pe-app/src/panels/levels.rs`, `histogram.rs`, `tool_panel.rs`; the eyedroppers' arithmetic (`tools::levels_eyedropper`, decision 98) and the clipping overlay (decision 92), which must never reach an export, a preview or the edits file.
8. **The checks themselves:** do they measure what the results file says?
   - `crates/pe-engine/tests/tone.rs`, `render.rs`, `golden.rs`, `samples.rs`; `crates/pe-app/tests/pacing.rs`, `image_tools.rs`, `clipping.rs`, `histogram.rs`, `persistence.rs`;
   - `crates/pe-app/examples/redraw_bench.rs` and the `--debug` readout (`debug.rs`), the source of every speed figure;
   - the Photoshop comparison for call C6 (results file, "Windows: Levels against Photoshop"): an engine export in a profile made for the check (ProPhoto primaries, sRGB curve) against Photoshop's own Levels on the same numbers. Is the method sound? The scratch tools used are not in the zip; we can send them.

## Already known: please don't report these again, but do say if you think we have judged one wrongly

- **Speed with the full tone on the laptop:** `Lots.tif` makes 13.4 to 13.6 edits a second against the target of 15 (Levels alone 28 to 29; `BAD.tif` 18 and 32 to 39; the strip 42 and 57). The Mac reaches 19 against its 30. Reported, not relaxed; Ste chose to go on (decision 64).
- **Two exceptions to "no file work on the UI thread"**, named in the plan: the export window's preset list and save, and the strip's folder listing.
- **No new delete anywhere in stage 2**; the thumbnail cache trim is out of this stage (S2-B2).
- **S2-F2's failed-copy path runs only on the Mac**: Windows always moves the file into place (decision in "What Task 1 did").
- **Windows won't hand a greyscale screen profile to the app**, so the "can't be used" notice could not be triggered there by hand; the tests cover it.
- **Small things seen by hand, not yet fixed:** the export window's "would overwrite your original" line stays after the name is changed until *Export* is pressed again; a scan copied into the open folder doesn't appear in the strip; Space-drag pan isn't limited; the top bar wraps *Export…* onto a second line in a narrower window.
- **Deferred from our reviews** (handover, Open items): an empty drag still bumps the revision; `edit` and `edit_dragging` repeat four lines; `click_on_image` can be one pixel off at reduced levels after a turn; pressing the eyedropper's button ends every kind of tool use (to change in Tasks 13 and 14); `grey_gamma` assumes identity curves (Task 14 revisits it).
- **CI** runs only when asked, and only on Windows; the four gates run on the Mac before each commit and on the PC at each milestone.
- **Hand checks on the PC:** the builder's own, driving the app (synthetic mouse and keys, screenshots read and compared by pixel; handover, On the PC, steps 13 and 14), and then **Ste's milestone check by hand on the PC** (17 November, at `fd357bc`, release build, copies of `Lots.tif` and a grey scan): dragging the Levels handles, a drag undone in one step, the three eyedroppers and Esc, the Alt-drag marks and *Clip*, export, and reopening with the Levels kept. All passed. **Ste's check by hand on the Mac** (18 November, at `e99e4ce`, release build, `Lots.tif` and a grey scan, the ten points of the Task 12 hand check): all passed.

## Where to read first

- `docs/superpowers/plans/2026-11-14-stage-2-handover.md`: the task table ("Where things stand"), "What Task N did" for each task, the decisions, and the Open items.
- `docs/superpowers/plans/2026-11-14-stage-2-results.md`: every measurement, Mac and Windows.
- The plan itself, above all "Global Constraints" and "Review Focus" (sixteen inputs, each pinned by a named test).
- `docs/superpowers/specs/2026-11-11-photo-editor-design.md`, sections 4.2 to 4.5, 8, 12.1 and 13.

## Out of scope

- Tasks 13 to 20 (Curves on screen, colour balance and saturation panels, black-and-white and toning panels, before and after, saved settings, shortcuts). Their maths is in the engine and in scope; their panels are not built.
- `samples/` (real scans) is not in the zip, so the tests that need it skip. Their results on both machines are in the results file.
- The laptop's figures can't be re-measured without the laptop; each is recorded with its commit.

## What we'd like back

- The same format as before: a score, a decision, and findings, each with an ID, severity, location, cause and a reproducing sequence where possible.
- Regression tests for confirmed findings, in a separate file, as before.
- **Your decision:** go on to Curves (Task 13), go on with conditions (which, and whether before Task 13 or before stage acceptance), or not yet. Include whether S2-F1, S2-F2, S2-F3 and R6-M1's remainder can be closed.

## Checks

- `cargo test --workspace`:
  - Windows: **812 passed, 0 failed, 4 ignored** at `fd357bc`, 17 November (run twice: once when decision 102 was built, and again for the milestone check);
  - macOS: **816 passed, 0 failed, 5 ignored** at `e99e4ce`, 18 November (812 at `7c62a0b`, Task 12, plus the four tests of decision 102); clippy and licences pass, golden files unchanged, `golden` and `samples` in release pass.

  The ignored tests are hand-run measurements, plus one Mac-only disk-full check; four tests are for one system only.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo deny check licenses`: pass on both.
- In release, with `samples/`: `cargo test --release -p pe-engine --test golden --test samples`: the 9 golden renders match exactly and all 21 samples pass, on both machines. `git diff --exit-code crates/pe-engine/tests/golden/` shows the three stage 1 files unchanged.
