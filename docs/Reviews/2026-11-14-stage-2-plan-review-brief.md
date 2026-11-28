# PhotoEditor: independent review of the stage 2 plan (brief)

**Snapshot:** `PhotoEditor-stage-2-plan.zip`. The archive comment gives the commit on branch `stage-2-tone-colour`. The code is stage 1 as accepted (`1266056`, merged into `main`); only documents have been added since.

**What this is:** a review of a **plan**, before any of it is built, as rounds 1 to 3 were for stage 1. Stage 1 was accepted on 14 November after your round 6 checks (`PhotoEditor-stage-1-final-signoff-verification.md`, 8/10, accept with conditions). This plan carries those conditions as its Tasks 1 and 2.

## What to review

`docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md`: twenty tasks for tone and colour. It covers the histogram, Levels, Curves, colour balance, saturation and vibrance, black-and-white and toning, saved settings and before/after. It has a first milestone (Levels from engine to panel on both machines) before Curves starts.

It has had an **in-house review** with three reviewers: 44 findings, all folded in, marked in the plan by ID. The findings and what was done with each are in `docs/Reviews/2026-11-14-in-house-review-stage-2-plan.md`. Please check whether those fixes hold, and look past them.

In order of risk, as we judge it:

1. **The engine's tone stage** (Tasks 3–8):
   - the maths of each tool;
   - the compiled per-channel table, indexed by the perceptual value, and its accuracy claims;
   - the black-and-white and toning definitions, and the channel counts after tone (a toned grey scan becomes three channels; a colour scan turned black-and-white becomes one);
   - the claim that a document with no tone produces byte-identical exports and previews to stage 1, and how that is guarded.
2. **Edits files format 3** (Task 3):
   - the 2 → 3 migration and the fixture written by the stage 1 code;
   - the bounded reading of curve points (moved into pe-engine);
   - `Tone::validate` and `make_valid`, and the 0–255-grid comparisons.

   These protect Ste's existing edits files.
3. **Redraw during a slider drag** (Task 9). Is the generation pacing sound against the worker and viewer as they are? Will the fast display path, if needed, be safe, and is its re-baselining of the display hashes acceptable?
4. **The app's concurrency** (Tasks 11, 12, 17, 18):
   - drag tokens;
   - sample replies carrying photo, version and document;
   - the two tile streams for split view;
   - preset jobs on the worker.

   Can any edit still land on the wrong photo or version?
5. **The stage 1 conditions** (Tasks 1 and 2): S2-F1 to S2-F3 and R6-M1's remainder. Does each meet the completion check you set? Task 1 must keep decision 36: export deletes nothing by name except its own temporary file.
6. **Files the app writes or reads in stage 2**: saved-settings presets (Task 18) and the thumbnail cache trim (Task 19, the only new delete). Are they fenced well enough?
7. **Tests and acceptance** (Task 20): do the named tests catch what they claim? Is the stage 1 golden guard real? Are the speed targets measured on the real path?
8. **Coverage** of the design for stage 2 (the plan's coverage table against design sections 4.2–4.5, 5.4, 8, 11, 12.1, 13 and 15 row 2).

## Already known: please don't report these again, but do say if we have judged one wrongly

- **Choices made for Ste (calls C1–C15 in the plan).** Each is his to change. C12 (at most 16 curve points, a change to a confirmed design call) Ste agreed on 14 November.
- **Stage 1 open items left open:**
  - `quick_preview_reads_little`;
  - the Windows half of `scan_swapped_in_before_rename_is_refused`;
  - the OneDrive check;
  - the export window's preset list and the strip's folder listing on the UI thread, named in the plan.
- **An independent read of stage 1's Tasks 5 and 6** (colour and scan loading) has not happened. If you have time, it is welcome. It isn't the focus of this round.
- **CI** runs only when asked, and only on Windows, because of GitHub's spending limit. The gates run on the Mac before every commit and on the PC at each milestone.

## Where to read first

- The plan, then the in-house review (both have plain-English companions, `-PLAIN.md`).
- `docs/superpowers/specs/2026-11-11-photo-editor-design.md`, sections 4, 5.4, 8, 11, 13 and 15.
- `docs/superpowers/plans/2026-11-12-handover.md`: stage 1's decisions (especially 31–36) and Open items, including the stage 2 conditions.
- The stage 1 code the plan builds on: `crates/pe-engine/src/{render.rs,export.rs,install.rs,doc.rs}`, `crates/pe-sidecar/src/{format.rs,migrate.rs,store.rs}`, `crates/pe-app/src/{worker.rs,session.rs,photo_state.rs,view/}`.

## Out of scope

- Building or running the stage 2 code: none exists yet. The stage 1 code builds and its tests pass (Mac 518, PC 516).
- `samples/` (real scans) is not in the zip.
- Stages 3 and later.

## What we'd like back

- The same format as before: a score, a decision on whether building can start, and findings. Each finding needs an ID, a severity, its place in the plan, the cause, and a concrete fix.
- Where a finding concerns existing code the plan relies on, a regression test if you can write one against stage 1, in a separate file, as before.
