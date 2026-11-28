# PhotoEditor: independent review for stage 2 acceptance (brief)

**Snapshot:** `PhotoEditor-stage-2-acceptance.zip`. The archive comment gives the commit on branch `stage-2-tone-colour`. The code is as at `bbcb435`; the commits after it add documents only (the last look by eye, Ste's acceptance and this brief).

**Previous rounds:** you reviewed the stage 2 plan (7/10, revise), re-checked it (8/10, accept with conditions), and reviewed the first milestone, Levels from end to end (`PhotoEditor-stage-2-milestone-review.md`, snapshot `86e7b4e`, 8/10, go on with conditions). You closed the four stage 1 conditions (S2-F1 to S2-F3, R6-M1's remainder) there. Our response, `docs/Reviews/2026-11-18-response-to-stage-2-milestone-review.md`, fixed S2-I1 to S2-I3 the same day (decisions 104 to 106, `61e078a`, your regression tests included).

**What this round is for:** stage 2 is built: all twenty tasks of `docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md`. The design's "done when" for stage 2 (design section 15, row 2) is: *the user can take an 8-bit scan from open to exported final with tone and colour they are happy with, without Photoshop.* Ste has given his acceptance (25 November). He wants an independent view before he decides on stage 2 and merges it into `main`. Our own Mac and PC stage reviews (plan Task 20 step 6, as for stage 1) run alongside this one and will be sent on when done.

## What to review

Everything since the milestone code (`fd357bc..bbcb435`) has **not had an independent review**: about 14,700 lines in 63 commits (29 of them touching code). Each task had our plan-match and code-quality checks, their fixes in; every departure from the plan is a numbered decision (104 to 166) in `docs/superpowers/plans/2026-11-14-stage-2-handover.md`. In order of risk, as we judge it:

1. **The milestone conditions, closed** (decisions 104 to 106): S2-I1 (Escape before the frame's replies), S2-I2 (the black and white eyedroppers round towards clipping), S2-I3 (only an ordinary file is looked into or replaced, and the look never waits). Your `review_stage2_milestone.rs` files are in, unchanged. **Please say whether each can be closed.**
2. **Curves on screen** (Tasks 13 and 14; decisions 107 to 125):
   - `crates/pe-app/src/panels/curves.rs`, `app/curve_keys.rs`, `app/curve_image.rs`, the curve parts of `tools.rs`;
   - the Curves eyedroppers' arithmetic (decision 119) and the on-image press, drag and marker (decisions 117, 118, 120 to 122);
   - the same late-reply and lifetime rules you checked for Levels: no reply, drag step or on-image press can land on another photo, version or opening, re-apply an undone step, or edit after Esc, a channel change or a tool change. Your milestone review asked for the Curves interaction tests and the Curves Escape and eyedropper equivalents: the Curves late-reply tests are in `crates/pe-app/tests/image_tools.rs` (from about line 975), the Curves Escape test in `crates/pe-app/src/app/curve_image.rs` (about line 176), and the keyboard tests in `app/curve_keys.rs`. (`eyedropper_precision.rs` and `review_input_order.rs` hold the Levels ones, S2-I1 and S2-I2.) There is no end-to-end precision test for the Curves black and white eyedroppers like S2-I2's: `tools::curves_eyedropper` takes the sample as it enters Curves (f32, nearest), not an exact value rounded towards clipping. We think a curve's bounded slope keeps this far under a 16-bit step, but it is not proven; please say if you disagree.
3. **Before and after** (Task 17; decisions 138 to 145): `crates/pe-app/src/before_after.rs`, the two streams in `worker.rs`, the GPU cache keyed by stream and the shared upload budget (`view/gpu_tiles.rs`, `view/viewer.rs`, `view/pacing.rs`), holding `\` and the split view. That "before" never reaches an export, a preview or the edits file.
4. **Saved settings, copy from the previous photo, curve presets** (Task 18; decisions 146 to 154): `crates/pe-app/src/settings_presets.rs` (reading files from elsewhere: bounded, unknown fields refused, names checked), `session/presets.rs`, `panels/settings_menu.rs`; `crates/pe-app/tests/settings.rs`. Presets are never replaced and never deleted (call C13).
5. **The other panels** (Tasks 15 and 16; decisions 126 to 137): `panels/balance.rs`, `saturation.rs`, `bw_toning.rs`, `slider.rs`. One drag one undo step, a typed number one edit; grey scans and toning on a black-and-white photo only (calls C2, C4, C5, C8).
6. **Shortcuts and the top bar** (Task 19 and after; decisions 155 to 163, 166): `shortcuts.rs`, `app/panel_shortcuts.rs`, `app/top_bar.rs`, `top_bar_layout.rs`, `steady_layout.rs`, `version_enter.rs`, the panels' scroll bar in `app.rs`. One row at every width; a second press of a panel shortcut folds the panel; a held key counts once.
7. **The checks themselves:** do they measure what the results file says?
   - the stage 2 checks of Task 20 (results file, "Task 20"), on both machines;
   - the Photoshop comparison for Curves (call C6, decision 165): `spikes/photoshop-curves` makes the check profile, the editor's exports and the Photoshop script, and compares every pixel. Is the method sound? (The Levels comparison's files, decision 103, are still not in the repository.)
   - `crates/pe-app/examples/redraw_bench.rs` and the `--debug` readout, the source of every speed figure.

## Already known: please don't report these again, but do say if you think we have judged one wrongly

- **The full-tone speed shortfall** (decision 164): with five tools on, `Lots.tif` makes 13.6 updates a second in the bench on the laptop against 15 (in the editor's own window, every laptop target is met: 28 to 44). On the Mac, in the window, `Lots.tif` 23 to 24 against 30, `BAD.tif` 30 to 31. Ste kept the targets and accepted the shortfall for stage 2; faster tone maths is the fix when speed work comes.
- **Two exceptions to "no file work on the UI thread"**, named in the plan: the export window's preset list and save, and the strip's folder listing. No new delete anywhere in stage 2; the thumbnail cache trim is out of this stage (S2-B2).
- **Small things seen by hand, not yet fixed:** the export window's "would overwrite your original" line stays after the name is changed until *Export* is pressed again; a scan copied into the open folder doesn't appear in the strip.
- **Deferred from our reviews** (handover, Open items): an empty drag still bumps the revision; `edit` and `edit_dragging` repeat four lines; `click_on_image` can be one pixel off at reduced levels after a turn.
- **Two ideas from Ste, not built:** a panel's title doesn't look clickable; the Curves eyedroppers show no change on the *Master* view.
- **Stage 1 items still open:** `quick_preview_reads_little`, the Windows half of `scan_swapped_in_before_rename_is_refused`, the OneDrive turn-and-close check.
- **CI** runs only when asked, and only on Windows; the four gates run on the Mac before each commit and on the PC at each step.
- **Hand checks:** every task from 13 to 19 was checked by Ste by hand on the Mac (all steps passed). On the PC (handover, On the PC, steps 15 to 26) Billy drove the hand checks of Tasks 13 to 19; Ste's own PC checks were the Levels milestone, the five-tool drag of decision 164 and the Photoshop look. The Photoshop look by eye passed on both machines (24 and 25 November).

## Where to read first

- `docs/superpowers/plans/2026-11-14-stage-2-handover.md`: the task table ("Where things stand"), "What Task N did", decisions 104 to 166, and the Open items.
- `docs/superpowers/plans/2026-11-14-stage-2-results.md`: every measurement, Mac and Windows, including Task 20.
- The plan, above all "Global Constraints", "Review Focus" and the Calls for Ste (C1 to C15).
- `docs/superpowers/specs/2026-11-11-photo-editor-design.md`, sections 4.2 to 4.5, 5.4, 8, 11, 12.1, 13 and 15.

## Out of scope

- Stage 3 and later (negative conversion, healing and the rest).
- `samples/` (real scans) is not in the zip, so the tests that need it skip. Their results on both machines are in the results file.
- The laptop's figures can't be re-measured without the laptop; each is recorded with its commit.

## What we'd like back

- The same format as before: a score, a decision, and findings, each with an ID, severity, location, cause and a reproducing sequence where possible.
- Regression tests for confirmed findings, in a separate file, as before.
- **Your decision on stage 2:** accept, accept with conditions (which, and whether before the merge or early in stage 3), or not yet. Include whether S2-I1 to S2-I3 can be closed.

## Checks

- `cargo test --workspace`:
  - macOS: **1010 passed, 0 failed, 8 ignored** at `bbcb435`, 25 November;
  - Windows: **1002 passed, 0 failed, 4 ignored** with the code as at `bbcb435` (the scroll bar fix, decision 166), 25 November.

  The ignored tests are hand-run measurements, plus one Mac-only disk-full check; some tests are for one system only.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo deny check licenses`: pass on both.
- In release, with `samples/`: `cargo test --release -p pe-engine --test golden --test samples`: the 9 golden renders match exactly and all 21 samples pass: on the Mac at `bbcb435`; on the PC at Task 20 step 2 (the code has changed since only in the panels' scroll bar). `git diff --exit-code crates/pe-engine/tests/golden/` shows the stage 1 files unchanged.
