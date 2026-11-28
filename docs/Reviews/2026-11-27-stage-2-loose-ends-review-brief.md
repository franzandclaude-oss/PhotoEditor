# PhotoEditor: independent review of stage 2's loose ends (provisional; brief)

**Snapshot:** `PhotoEditor-stage-2-loose-ends.zip`. The archive comment gives the commit on branch `stage-2-tone-colour`. The code is as at `1876293`; the commits after it add documents only (decision 194's write-up, PC step 30, the tidied open items and this brief).

**Previous rounds:** you reviewed stage 2 for acceptance (`PhotoEditor-stage-2-acceptance-review.md`, 8/10, accept with conditions S2-A1 to S2-A4) and then checked our fixes on the Mac (`PhotoEditor-stage-2-acceptance-fixes-verification.md`, at `09fddd9`: 9/10, S2-A1 to S2-A4 closed on the Mac). You left the merge sign-off waiting on the Windows results and on two carried items of the acceptance record.

**Why provisional:** two things are still to run, and their results will be sent on when done; neither is expected to change code:
- **PC step 30** (handover, On the PC): the gates on the final code (expected 1065 passed, 0 failed, 4 ignored) and the speed bench on the laptop for decision 194.
- **The Mac half of the Google Drive round trip** (handover, Open items): a folder edited on the Mac, opened and changed on the PC, brought back to the Mac. The PC's half passed (26 November).

## What this round is for

1. **The Windows results and the carried items** that your fixes check asked for:
   - **PC step 28** (26 November, at `17c0022`): the acceptance fixes on Windows. Gates pass; **1016 passed, 0 failed, 4 ignored**, as worked out. S2-A1 on Windows: `preset_temp_ownership` (2) and `settings` (35) pass, with no sharing or access error. One Windows-only lint fix: `review_acceptance.rs` imported `super::*` for its Unix-only tests; that import is now `#[cfg(unix)]`, and no test changed. Release golden 9 of 9 and samples pass; golden files unchanged. Handover, step 28; results file, "PC step 28".
   - **Ste's run on the PC:** done and passed (Ste, 26 November).
   - **The independent read of stage 1's Tasks 5 and 6:** already done. Your round 5 review (13 November, snapshot `e2d902d`) had both by name in its brief (`docs/Reviews/2026-11-13-round-5-review-brief.md`, items 1 and 2); its R5-M1 and R5-M2 were found there and fixed. Handover, Open items, "Two of the before-merge items settled".
   
   **Please say whether S2-A1 to S2-A4 can now be closed for Windows, and whether the carried items are settled.**
2. **The loose ends.** Ste asked for every open item to be finished in stage 2 rather than carried into stage 3. This work has **not had an independent review**: 35 code commits since `09fddd9`, about 2,900 lines added in 39 files. Each batch had our own independent check, with its fixes in. Every departure is a numbered decision, **176 to 194**, in `docs/superpowers/plans/2026-11-14-stage-2-handover.md`.

## What to review, in order of risk as we judge it

1. **Files the app writes, and what it never deletes** (S2-B2's rule: nothing is deleted or replaced by name; the app deletes nothing but its own `create_new` temporary file, through its own handle).
   - **Decision 186, the sidecar store:** `crates/pe-sidecar/src/store.rs`. The sweep of old hex-named temporary files on `load` is gone. `copy_new` is now `copy_new_from(open, to, created)`: it opens the source first (retried), makes the copy with `create_new` (retried), registers it, then fills it, retrying the fill in the same file. On failure it empties the file through its own handle (`set_len(0)`) and leaves it. `retrying` and `is_held` treat Windows ACCESS_DENIED, SHARING_VIOLATION and LOCK_VIOLATION as held.
   - **Decision 187, the thumbnail cache:** `crates/pe-app/src/strip/thumbs.rs` and `pe_engine::open_to_rewrite_without_following`. One file per scan in `thumbs2/`, named by a hash of the scan's path, with a 76-byte header (magic, version, validity key, body checksum). It is made with `create_new`, or rewritten in place through its own handle, and only if it is an ordinary file that starts with our magic, is empty, or is all zeros. On Unix the open uses `O_NOFOLLOW | O_NONBLOCK` and refuses anything with more than one link. On Windows it uses `FILE_FLAG_OPEN_REPARSE_POINT` and refuses reparse points and anything that is not a file. No rename, no delete, and the old `thumbs/` folder is never touched.
   - **Decision 180, the folder's remembered film:** `save_folder_memory`. A `create_new` temporary file, and only the rename is retried. On failure the file is emptied through its handle and left, and the failure is written to stderr.
   - **Decision 183, export presets:** a `create_new` temporary file with its own prefix, and the `export_preset_io` lock held from the disk work to posting the answer.
   - **Decision 181, the test** `link_at_destination_does_not_reach_the_scan`: a link put at the destination after the last check makes the export fail and never reaches the scan.
2. **Work moved off the UI thread** (decisions 182 to 185). The strip's folder listing and the export presets' list and save are now worker jobs (`Job::ListFolder`, `Job::ListExportPresets`, `Job::SaveExportPreset`), with tokens, and stale answers are dropped. A `Saved{Ok}` list is accepted whatever its token. The strip lists its folder again 3 seconds after the last answer, and when the window regains focus. With these, the UI thread does no file work at all. The test worker pool is pinned to 4 threads (decision 185; `PE_TEST_POOL_THREADS` overrides), because three tests hold one job and wait for another.
3. **Speed.**
   - **Decision 188 (PC):** the tone stage's saturation and vibrance read their encodes and decodes from the `Encoding` tables (`SaturationPlan::apply_with_tables`). This changes output: worst 9.5e-7 in linear against the exact plan, and the stage against `reference_tone` worst 6.0e-7, under the rule of 8.6e-6. Golden `tone_colour.tif` moved by 1 (±2 allowed). The screen and export still share one path. **Please check that this stays inside the design's accuracy rule and the one-path rule.**
   - **Decision 194 (Mac):** the exact path of `ToneStage::run` works in blocks of 64 pixels, in passes, bit for bit as before. Test `blocked_run_is_the_per_pixel_loop_bit_for_bit`; our check found no Critical or Important issue.
   - Results: the laptop went from 13.6 to 18.6 a second (target 15). The Mac went from 18.2 to 29.0–29.4 on `Lots.tif` (target 30) and from 22.4 to 35 on `BAD.tif`. Results file, the last three sections.
4. **Smaller fixes:**
   - decision 176: an eyedropper after a turn maps through the source pixel (`Geometry::output_of`);
   - decision 177: a drag that comes back to where it began keeps the same document `Arc`;
   - decision 179: the export window's message belongs to what it was about;
   - decision 178: `quick_preview_reads_little`.
5. **Ste's ideas and the panel names** (decisions 189 to 193):
   - colour channels' Levels marks and Curves outlines shown on the Master view;
   - titles that look clickable;
   - title-case panel names.
   
   These were hand-checked by Ste on the Mac and by Billy on the PC.

## Already known: please don't report these again, but do say if you think we've judged one wrongly

- **On Windows the thumbnail cache does not refuse a hard-linked file** (decision 187). There is no cheap link count on that open; the code says so. On Unix it is refused.
- **After a crash, a sidecar temporary file can stay in the folder** (decision 186). This is the cost of deleting nothing by name.
- **A drag that comes back to where it began still leads to one save of identical content** (decision 177). There is no redraw and no histogram dimming.
- **`Lots.tif` is 0.6 a second short of the Mac's 30** with five tools on (decision 194). `BAD.tif` is over.
- **The Levels Photoshop comparison's files (decision 103) are still not in the repository.** The Curves ones are (`spikes/photoshop-curves`).
- **The old `thumbs/` cache folder is left in place** for Ste to remove by hand.
- **The OneDrive check is dropped** (Ste does not use OneDrive with the editor). **A Google Drive round trip takes its place.**
- **CI runs only when asked, and only on Windows.**

## Where to read first

- **`docs/superpowers/plans/2026-11-14-stage-2-handover.md`:**
  - decisions 176 to 194;
  - On the PC, steps 28 to 30;
  - Open items: "Loose ends to finish in stage 2" and "Left before the merge".
- **`docs/superpowers/plans/2026-11-14-stage-2-results.md`**, from "PC step 28" on.
- **Your two previous reports**, and our response, `docs/Reviews/2026-11-26-response-to-stage-2-acceptance-review.md`.

## Out of scope

- Stage 3 and later.
- `samples/` (real scans) is not in the zip, so the tests that need it skip. Their results on both machines are in the results file.
- The laptop's figures can't be measured again without the laptop. Each one is recorded with its commit.

## What we'd like back

- **The same format as before:** a score, a decision, and findings. Give each finding an ID, a severity, a location, a cause and, where possible, a reproducing sequence.
- **Regression tests** for confirmed findings, in a separate file.
- **Your decision on the merge into `main`:** whether S2-A1 to S2-A4 close on Windows, whether the carried items are settled, and whether the loose ends are fit to merge. If there are conditions, say which and whether they come before the merge. Step 30 and the Drive round trip will follow; say if you want either before you decide.

## Checks

- **`cargo test --workspace`:**
  - **macOS:** **1081 passed, 0 failed, 9 ignored** at `1876293`, 27 November;
  - **Windows:** **1064 passed, 0 failed, 4 ignored** at `6f8ae37`, 26 November. That is the code before decisions 192 to 194. Step 30 expects 1065/0/4 on the final code.

  The ignored tests are hand-run measurements, plus one Mac-only disk-full check. Some tests are for one system only.
- **`cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo deny check licenses`:** pass on both systems.
- **In release, with `samples/`:** `cargo test --release -p pe-engine --test golden --test samples` gives golden 9 of 9 and samples pass, on the Mac at `1876293` and on the PC at `9964c03`. `git diff --exit-code crates/pe-engine/tests/golden/` shows no output.
