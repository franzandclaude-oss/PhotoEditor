# PhotoEditor: independent review for stage 1 acceptance, round 6 (brief)

**Snapshot:** `PhotoEditor-stage-1-foundation.zip`. The archive comment gives the commit on branch `stage-1-foundation`. The code is as at `dbe5dc0`, after R5-M3 and IH-14 were fixed; the commit given is a documentation-only one after it, which adds the PC's results.

**Previous rounds:** round 5 reviewed `e2d902d` (7/10, conditional go); the check of our response to it reviewed `42a7f5b` (8/10, go for the viewer). Both reports and our responses are in the zip, under `docs/Reviews/`.

**What this round is for:** Ste wants an independent view before he accepts stage 1. The design's "done when" for stage 1 (design section 15) is: every sample opens correctly on both machines, including the 23,651 px strip and the HDRi RAW shown as the raw negative it is; the memory and speed targets are met on the laptop; and a cyanoneg-ready export goes through cyanoneg without Photoshop. Our two stage reviews say these are met: `docs/Reviews/2026-11-14-mac-stage-1-review.md` and `2026-11-14-pc-stage-1-review.md`.

## What to review

Everything since `42a7f5b` has **not had an independent review**: about 10,000 lines in 34 commits, most of them the parts of the app you can see. In order of risk, as we judge it:

1. **Export, from end to end** (handover decision 31, and the speed-up in decision 32):
   - `crates/pe-engine/src/export.rs`: the temporary file, rename and identity checks that keep the scan safe; the band rendering, now with output conversion, quantising and compression across all cores (`575686d`); the dither's row numbers.
   - `crates/pe-engine/src/resize.rs`.
   - `crates/pe-io/src/tiff_write.rs`: hand-written, with strips compressed in parallel.
   - The export window, presets and the per-folder memory: `crates/pe-app/src/export/`, `exports.rs`. Also the background export job in `worker.rs`.
2. **The window and tiled viewer** (decisions 25 and 29):
   - `crates/pe-app/src/view/`: `transform.rs` (the view maths), `viewer.rs`, `gpu_tiles.rs`.
   - The worker's tile list: the in-flight cap, stale generations, and `want_tiles` and `dispatch` in `worker.rs`.
3. **The window's control of the session** (decisions 26 and 28): `app.rs`, `panels/`, `shortcuts.rs`. Above all the close path (IH-9's save-queue shutdown, `380558b`) and what the banners offer, including the wording of *Discard* (your verification asked that it not suggest a return to the state at opening).
4. **The screen's colour profile and the notices** (decision 27): `display_profile.rs`, `notices.rs`.
5. **The thumbnail strip** (decision 30): `crates/pe-app/src/strip/`, and the thumbnail jobs in `worker.rs`. Stored JPEGs are refused by their header before they are decoded.
6. **R5-M3 and IH-14, fixed since your verification** (`68b372d`, `dbe5dc0`; handover decision 33):
   - the container check in `crates/pe-sidecar/src/container.rs`, run before the zip reader on every read;
   - the bounded list reading in `format.rs`;
   - the fixed format 1 file in `crates/pe-sidecar/tests/data/`.

   Your `review_round5.rs` is in unchanged; its largest allocation before refusal is now 65,557 bytes. Please verify against the acceptance you set: ZIP64, contradictory fields, actual records, duplicate names, a declared count that can't bypass the budget, one shared protected path, bounded JSON collections, and the historical format 1 fixture. The metadata budget we chose is 16 MiB.
7. **The stage review fixes** (14 November): IH-7, IH-8, IH-10, IH-11, IH-12 and IH-15 (`2e1066c` to `2306d00`). The status table is at the end of `docs/Reviews/2026-11-13-response-to-round-5-review.md`.
8. **Task 17's checks:**
   - `crates/pe-engine/tests/golden.rs` and its files;
   - `crates/pe-engine/tests/samples.rs`;
   - `crates/pe-app/src/debug.rs`, the `--debug` readout the laptop figures were read from.

   Do they measure what the results file says they measure?

## Already known: please don't report these again, but do say if you think we have judged one wrongly

- **IH-13 (accepted by Ste as a known limit):** the 64-bit profile hash used in cache keys (comment on `IccProfile::hash`).
- **CI:** since 14 November it runs only when asked, and only on Windows, to stay within the free minutes. The last green run is at `711c0b4`; the two runs asked for since were refused by GitHub before starting (spending limit). In its place, the four gates run on the Mac before every commit and on the PC at each milestone (figures below).
- **Not written:**
  - `quick_preview_reads_little` (needs a counting reader);
  - the Windows half of `scan_swapped_in_before_rename_is_refused`.
- **Left for later:**
  - the thumbnail cache is never trimmed;
  - the top bar wraps onto two or three rows with a long file name;
  - the OneDrive turn-and-close check was skipped at Ste's choice (OneDrive is not running on the PC);
  - several PC hand checks were made by the builder driving the app rather than by Ste, and the PC's smoothness was measured but not judged by eye.
- **By design:**
  - a JPEG export holds the whole image once (granted from the memory ledger first);
  - the export now uses every core, about 100 MB more at its peak.
- **The plan's `tiles_skipped` expectation was wrong** and was corrected, not the app (`d3ae042`; the reasoning is in the results file).

## Where to read first

- `docs/superpowers/plans/2026-11-12-handover.md`: decisions 24 to 32 cover everything since `42a7f5b`. The Open items list what is left.
- The two stage reviews (above). They differed on one point, the round 5 small items, which has since been settled: all are fixed or decided.
- `docs/superpowers/plans/2026-11-11-stage-1-results.md`: every measurement, Tasks 13b to 17, Mac and Windows.
- `docs/superpowers/specs/2026-11-11-photo-editor-design.md`, sections 12, 13 and 15: what stage 1 was meant to be.

## Out of scope

- Stages 2 and later (tone, negative conversion, healing and the rest). The design's targets for these are listed in the stage reviews as not yet measurable.
- `samples/` (real scans) is not in the zip, so the tests that need it skip. Their results on both machines are in the results file.
- The laptop's figures can't be re-measured without the laptop; they are recorded with the commit they were taken at.

## What we'd like back

- The same format as round 5: a score, a decision, and findings, each with an ID, severity, location, cause and a reproducing sequence where possible.
- Regression tests for confirmed findings, in a separate file, as before.
- **Your decision on stage 1:** accept, accept with conditions (which, and whether before or early in stage 2), or not yet. Include whether R5-M3 and IH-14 can now be closed.

## Checks

- `cargo test --workspace`:
  - macOS: **496 passed, 0 failed, 2 ignored**, at `dbe5dc0`, 14 November;
  - Windows: **494 passed, 0 failed, 2 ignored**, with the code as at `dbe5dc0` (run at `127dba0`, recorded in `2f959a2`), 14 November. Your `review_round5.rs` gives the same largest allocation there, 65,557 bytes.

  The two ignored tests are hand-run measurements; two sidecar tests are macOS only.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo deny check licenses`: pass.
- In release, with `samples/`: `cargo test --release -p pe-engine --test golden --test samples`: the 3 golden renders match exactly and all 21 samples pass, on both machines.
