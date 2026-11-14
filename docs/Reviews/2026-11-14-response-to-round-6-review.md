# Response to the round 6 review

**Date:** 14 November 2026
**Review answered:** the independent stage 1 acceptance review, `PhotoEditor-stage-1-acceptance-review-round-6.md` (snapshot `c359791`, code as at `dbe5dc0`; 7/10, not yet; findings R6-B1, R6-M1, R6-M2).

**Commits:**
- `977ac83`: R6-B1, R6-M1 and R6-M2, with the review's tests;
- `6c9e114`: R6-B1 fails safe where a file's identity is unknown;
- the next commit: the mid-export rename test split by platform (below).

Handover decision 34.

**Regressions:**
- The review's `crates/pe-engine/tests/review_round6.rs` and `crates/pe-app/tests/review_round6.rs`, unchanged.
- Our own tests:
  - five in `crates/pe-engine/tests/export.rs`, one of them Mac only and one Windows only;
  - two in `pe-app` `display_profile.rs`;
  - two in `pe-app` `debug.rs`.

## Summary

All three findings are accepted and **all three are fixed in this milestone**, as the review prefers. That was Ste's choice. The review's three tests were added unchanged and failed as reported before the fixes. On the Mac:
- export returned `Ok(())` and replaced the moved original;
- the screen-profile test returned `Color(Mismatch("a colour image needs an RGB profile"))`;
- the gap readout returned 0 ns against 1.5 s.

All three now pass, including with the review's exact command (`--locked`). Each of our own tests was also seen to fail first. The aged-out gap test was first written so that it passed before the fix. It was rewritten to read the gap after the last frame, so that it fails, and was then shown to catch the fix's filter being removed.

**What remains for the review's sign-off package:** the Windows run of the new tests (R6-B1 asks for both platforms) and the laptop re-measurement with the corrected readout (R6-M2). Both are for the PC; see Next.

The closures of R5-M3, IH-14 and IH-9 are noted, and nothing in them was changed.

## Status

| ID | Decision | Fixed in | Tests |
|---|---|---|---|
| R6-B1 | Accepted, fixed | `977ac83`, `6c9e114` | the review's `export_keeps_the_loaded_original_safe_after_it_is_renamed`; `a_renamed_scan_is_still_refused_as_the_destination`, `a_scan_renamed_onto_the_destination_during_export_is_refused` (macOS), `the_held_scan_cannot_be_renamed_onto_the_destination_during_export` (Windows), `without_the_scans_identity_an_existing_file_is_never_replaced`, `a_renamed_scan_still_exports_elsewhere` |
| R6-M1 | Accepted, fixed | `977ac83` | the review's `display_profile_falls_back_when_parsed_profile_cannot_draw_rgb_tiles`; `a_profile_that_cannot_draw_colour_gives_srgb`, `colour_profiles_are_kept_as_they_are` |
| R6-M2 | Accepted, fixed; the laptop figures are to be measured again | `977ac83` | the review's `frame_gap_readout_reports_a_stall_longer_than_its_one_second_window`; `a_gap_that_began_before_the_second_still_counts`, `a_gap_whose_end_has_aged_out_no_longer_counts` |

## R6-B1: export guards the file that was opened

**Change (`crates/pe-engine/src/export.rs`, `refuse_the_scan`):** the destination is refused (`WouldOverwriteScan`) if either of these is true:
1. it is the file that was opened, compared by the identity recorded at load (`scan.source.file_id`: device and inode, or volume serial and file index on Windows) with the identity of the file at the destination now (`source.rs`, `identity_at`), wherever that file has been moved or renamed since;
2. it is whatever now has the scan's name. This is the check as it was, by `same_file`, and it is kept.

It runs at the same two points as before: before anything is created, and again just before the rename into place. A destination with nothing at it, not even a link, is never refused.

**Fails safe (`6c9e114`).** If the opened file's identity was not reported, or the destination's can't be read, an existing destination is refused, because it could be the scan. A new file is still written. This is the review's "required identity/handle checks must fail safely when unavailable".

One consequence: an existing file the app can't open for reading, or a broken link at the destination, can't be replaced by an export. The message is the same "That would overwrite your original scan". We know of no case where this happens on a local disk on either platform (both always report an identity), and judged a safe refusal better than a guess.

**Decision (Ste): a moved scan still exports.** The review's fix text also suggests refusing with a source-changed error when the file at the scan's path no longer matches what was loaded. We have not done that. Export reads the scan's pixels from memory (`level0`), never from the file again. So a scan renamed or moved while open can still be exported safely to any other name. Only the original itself, wherever it now is, is protected. `a_renamed_scan_still_exports_elsewhere` pins this behaviour.

**The review's acceptance list:**

| Asked for | Where |
|---|---|
| The review's test passes unchanged | `review_round6.rs` (pe-engine) |
| Renamed source, old path missing | `a_renamed_scan_is_still_refused_as_the_destination` |
| Replacement before export | the review's test (a different file at the old name; the moved original is refused) |
| Replacement before commit | `a_scan_renamed_onto_the_destination_during_export_is_refused` (macOS: the original renamed onto the destination after the pixels are written, before the second check, is refused); on Windows, `the_held_scan_cannot_be_renamed_onto_the_destination_during_export` (the export holds the scan, so the rename itself fails and the export completes with the original in place; first run will be on the PC, as it can't be built on the Mac); and the existing `scan_swapped_in_before_rename_is_refused` |
| Hard link, symbolic link | existing `link_at_destination_does_not_reach_the_scan`, `scan_swapped_in_before_rename_is_refused` |
| Cancellation, ordinary success | existing `failed_export_keeps_the_existing_destination`, `cancel_removes_only_its_own_temp`, and the export tests throughout |
| Identity unavailable | `without_the_scans_identity_an_existing_file_is_never_replaced` |
| The original and any existing destination survive every refusal; no temporary file left | each refusal test compares bytes and checks that no `.part` file is left |
| Windows | **Run on the PC, 14 November at `d364d81`:** `the_held_scan_cannot_be_renamed_onto_the_destination_during_export` passes on its first run; the review's `export_keeps_the_loaded_original_safe_after_it_is_renamed` and every other export test pass |

**Windows hold.** `hold_scan` still opens the scan by its name when the export starts. So if the original was renamed before the export began, it holds the file now at that name, not the original. The identity checks at both points cover that case. The narrow window after the second check and before the rename into place is unchanged. It is the case behind the open item "the Windows half of `scan_swapped_in_before_rename_is_refused`", which stays open.

## R6-M1: an unusable screen profile falls back to sRGB

**Change (`crates/pe-app/src/display_profile.rs`, `read_display_profile`):** a parsed profile is used only if both conversions the renderer makes to the screen can be built for it: grey working data to RGB, and RGB working data to RGB (`FromWorking::new`). Otherwise sRGB is used, as it already was for a profile that can't be parsed. The check runs on the worker, once per profile read (on a screen change, or once a second while the window is in front), not per tile.

**Tests:** greyscale profiles (Gray Gamma 2.2 and linear grey) give sRGB. sRGB, Adobe RGB, ProPhoto and Display P3 are kept exactly. Switching to a usable profile still takes effect through `DisplayProfileState::on_result`, as `changed_profile_reports_true` already covers.

**Not changed:** the fallback is silent, as the unreadable-profile fallback already was. The worker still drops a tile's error with `.ok()`. With this fix the screen profile can no longer cause a tile to fail every time, and we know of no other cause. We have not built the "don't retry a deterministic failure" part. It is listed in the handover's Open items for stage 2, so it is not lost.

## R6-M2: the longest-gap readout

**Change (`crates/pe-app/src/debug.rs`, `FrameRate::longest_gap`):** consecutive frames are paired first, then each gap counts while the frame that ended it is inside the last second, however long before that the gap began. `tick` already kept the frame before the window, and nothing else changed. `per_second` keeps its own meaning.

**What this means for the recorded figures:**
- The old readout showed any gap shorter than one second: both its frames were inside the window from the moment it ended until one second after it began.
- What it could not show was a stall of one second or more, which is the review's finding.
- So the recorded "longest gap 18 to 29 ms" figures (results file, Task 17 → Windows) are sound as far as they go, but they do not show that no stall of a second or more happened.

As the review asks, the laptop drag and drag-while-exporting checks are to be repeated with the corrected readout. The results file says so beside the figures.

## Results

| Where | Commit | Result |
|---|---|---|
| Mac, the four gates | the platform-split commit | fmt, clippy, licences pass; `cargo test --workspace` **507 passed, 0 failed, 2 ignored** (496 at the snapshot, plus 11) |
| Mac, release | `6c9e114` (no engine code changed since) | `cargo test --release -p pe-engine --test golden --test samples`: golden largest difference 0; 21 of 21 samples pass |
| Windows, the four gates | `d364d81` | fmt, clippy, licences pass; `cargo test --workspace` **505 passed, 0 failed, 2 ignored**, as expected |
| Windows, the review's tests | `d364d81` | `cargo test -p pe-app -p pe-engine --test review_round6 -- --nocapture`: all 3 pass (`frame_gap_readout_reports_a_stall_longer_than_its_one_second_window`, `display_profile_falls_back_when_parsed_profile_cannot_draw_rgb_tiles`, `export_keeps_the_loaded_original_safe_after_it_is_renamed`) |
| Windows, release | `d364d81` | golden largest difference 0; 21 of 21 samples pass, byte for byte unchanged |
| Windows, R6-M2 drag checks (laptop, `--debug`, corrected readout) | `d364d81` | synthetic 120 HDRi RAW at 100%, middle-button drag: **60 to 61 frames a second, longest gap 18 to 42 ms**. Dragging while it exports (TIFF preset, LZW; the export took 3.2 s): **61 to 62 frames a second, longest gap 26 ms mid-export, 59 to 64 ms in the second around the export's end**. No stall near a second. (Two early readings of 20 and 34 frames a second with a 252 ms gap were the automation's fault: the pointer had reached the screen edge and stopped, so the app idled at the readout's 250 ms repaint; repeated with the pointer kept on screen.) Ste offered the chance to judge it by eye |

## Next

1. **On the PC (handover step 9):**
   - `git pull`, then the four gates (expected 505 passed: the Mac's 507, less its two Mac-only sidecar tests and the Mac-only rename test, plus the Windows-only one);
   - `cargo test -p pe-app -p pe-engine --test review_round6 -- --nocapture`;
   - golden and samples in release;
   - then, with `--debug`, the drag and drag-while-exporting checks on the made-up 120 file, reading the corrected longest gap.

   Record the results in the PC stage review and the results file.
2. **Then a focused sign-off check by the independent reviewer**, on the commit with the PC's results, as the review proposes: R6-B1's fix and its tests on both platforms, and the dispositions above.
3. **Then Ste's decision on stage 1.**
