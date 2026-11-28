# Response to the stage 2 loose-ends review

**Date:** 27 November 2026
**Review answered:** `PhotoEditor-stage-2-loose-ends-review.md` (snapshot `5e8ec2d`, implementation `1876293`): 9/10, **accept with conditions**. S2-A1 to S2-A4 closed across platforms; Ste's PC acceptance and the stage 1 Tasks 5/6 read settled. One new finding, S2-L1 (P2), before the merge; PC step 30 on the final revision and the Drive checks before the merge decision.
**Fixed on:** `stage-2-tone-colour` (handover, decision 195).

## Dispositions

| ID | What changed | Tests |
|---|---|---|
| **S2-L1** P2 | **Accepted; fixed as the review proposes.** `read_preset` (`crates/pe-app/src/export/presets.rs`) opens with `pe_engine::open_without_waiting`, refuses the file unless the opened handle is an ordinary file, then reads under the 64 KB cap as before. The check is on the handle, not the listed path, so a substitution after the listing is covered too. Links are still followed: the export presets' listing never skipped them, so this keeps that policy (the settings presets, which skip links, keep their no-follow reader). The `export_preset_io` lock and the answer ordering are unchanged. On Windows, `open_without_waiting` is `File::open`, and the same handle check applies. | The review's `review_stage2_loose_ends.rs`, added as given apart from `cargo fmt`. On `5e8ec2d`: **1 failed** ("waited for a FIFO writer for 3 seconds"), 1 ignored. After: **1 passed**, 1 ignored. The 31 `exporting` tests pass, covering ordinary, corrupt and oversized presets and the order of answers. |

## Checks

- **Mac:** fmt, clippy and licences pass. `cargo test --workspace`: **1082 passed, 0 failed, 10 ignored**: 1081 plus the review's test, with its child helper as the extra ignored one. No engine change, so nothing drawn or exported can change.
- **Windows: PC step 30 done (27 November) at `1f5a407`**, the head with this fix (plus one design-note commit). fmt, clippy and licences pass; **1065 passed, 0 failed, 4 ignored**, as worked out (the new test file is Unix-only); release golden 9 of 9 and samples pass, golden files unchanged. Speed: `Lots.tif` 18.6 to 18.8 a second, `BAD.tif` 28.2 to 28.4 (the stage 321 → 257 ns a pixel; each `Lots.tif` edit still 3 frames). Results file, "PC step 30".

## On the other points

- **Step 30 on the final revision.** Agreed. The handover's step 30 now names decision 195 and asks for the commit to be written down.
- **The Drive round trip.** Agreed for the Mac return leg (Levels gamma 1.50, other edits kept): done before the merge decision, with results to follow. **The early copy does not apply.** Ste moves folders with the Google Drive website, not the Drive app; there is no Drive client on the Mac. The browser hands over a download only once it is complete, as one zip, and a broken download leaves no usable zip. So a folder can't be opened before it has fully arrived in this workflow. If Ste ever uses the Drive app, the check comes back.
- **Speed.** Agreed: `Lots.tif` at 29.0 to 29.4 a second is recorded as 0.6 short of the Mac's 30, under decision 164's accepted exception, and not as meeting it.
- **The remembered-film timeout.** Agreed: decision 180 retries and reports; the cause of the original one-off Windows timeout is still unproven, and the handover says so.
- **Sidecar `Temps` cleanup.** Agreed: a save still removes its own new temporaries by path, within the accepted ownership boundary. The brief's "nothing but its own `create_new` temporary file" meant that boundary, not that every by-path delete is gone.

## Next

PC step 30 on this revision, and the Drive return leg (Ste, next at the PC). Then those results go back to the reviewer for the merge decision, on one pinned revision.
