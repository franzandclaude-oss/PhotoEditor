# Response to the implementation review (round 4)

**Date:** 13 November 2026
**Review:** `PhotoEditor-implementation-review-round-4.md` (snapshot `33dd111`)
**Regressions:** `crates/pe-app/tests/review_regressions.rs`

## Summary

All four findings are accepted. The five supplied regressions were added unchanged first, and all five failed on this Mac at `33dd111`, as reported. All four are now fixed. The regression file has 12 tests, and `pe-sidecar` has two more.

Three of the supplied tests needed their assertions changed, because the fix replaces an acceptance with a refusal or a dropped result. The review allowed for this. Each change is noted in the test file.

**Results on this Mac:** `cargo test --workspace`: 316 passed, 0 failed, 2 ignored. That is the 302 from before, plus 12 review regressions and 2 sidecar tests. `cargo clippy --workspace --all-targets -D warnings` and `cargo fmt --check` are clean. Both counter tests also pass with `--release`. **Windows has not been run at this commit yet.**

## Findings

### R4-B1. Reload could make an older save win — accepted, fixed

The diagnosis is correct. Installing carried edits reset `revision` to 1 but kept `count_base` from the disk, so counts below the carried snapshot's could be issued.

**Rule now held by `PhotoState`:** the `save_count` of what is held (`count_base + revision`) never goes down within an opening. Every snapshot handed out is therefore at least as high as any before it, and one made after a further change is strictly higher.
- **Carried edits:** the count is raised above `carried.save_count` (`count_above`). The carried snapshot is the newest the previous opening produced, so it bounds every save of that opening still in the queue.
- **`discard_unsaved`:** moves `revision` back with `rewind`, which raises `count_base` by the same amount, and never below `last_saved.save_count`.
- **`acknowledge`:** `count_base` becomes the larger of itself and the written count. It is never lowered by a late acknowledgement.
- **Use orphan:** the larger of the current base and the orphan's count. The change that follows puts the next save above it.

**Tests:** the supplied `reloaded_carried_edits_should_win_over_an_older_save_beside_the_scan` passes unchanged (the newer fallback count is now 12, not 3). Two more:
- `twice_reloaded_edits_with_an_existing_sidecar_win_after_restart`: an existing sidecar, a save acknowledged before the reload, two reloads in a row, and a version added afterwards. Restart restores both the document and the version names.
- `reloaded_edits_saved_beside_the_scan_win_over_an_older_fallback_save`: the other direction of fallback handover.

With the carried-count line switched off, the supplied test and the double-reload test fail again. The reverse-direction test still passes, because a save beside the scan already clears the fallback copy. It is kept as a guard.

**Not done:** writer-side validation of counter progression, which the review offered as an optional second defence. The ordering decision stays in one place.

### R4-B2. A stored counter could panic — accepted, fixed

**Change:** `MAX_SAVE_COUNT = 2^53 − 1` in `pe-sidecar`. `Sidecar::validate` rejects a higher `save_count`, so it is applied both on load and before any write. Such a file is "damaged" and takes the existing backup / *damaged, no backup* path. In `current_sidecar`, `count_base + revision` is now `saturating_add`. With every loaded count at or below `2^53 − 1` it cannot saturate in practice. If it ever went above the limit, the save's own validation refuses it as an ordinary, recoverable failure: no panic, no wrapped count, and no tie written to disk.

**Tests:** the supplied test asserted that `u64::MAX` is *valid*. It now asserts that it is refused, that the photo opens as `EditsDamaged`, and that autosave does not panic (`an_impossible_stored_save_counter_is_damaged_not_a_panic`). There are also two boundary tests:
- `counting_past_the_highest_save_counter_fails_the_save_safely`: `MAX − 1` saves to exactly `MAX`. The next save fails cleanly and the file on disk is unchanged.
- `a_save_count_above_the_limit_is_damaged_and_never_written` (in `pe-sidecar`).

### R4-M1. Accepted profiles/versions could make every save fail — accepted, fixed (first part)

**Change:** `Sidecar::fits_in_file` counts the serialised `edit.json` without keeping it, using the same encoder and limit as `save`. `PhotoState::would_fit` asks it about a proposed change. A profile read whose result would not fit is refused with a `ProfileRefused` banner. *Add version* that would not fit is refused with a new `Refusal::TooLarge`. In both cases the working state is untouched.

**Tests:** both supplied tests now expect the refusal and then check that saving still works:
- `accepted_custom_profile_should_remain_saveable`: the 13 MiB profile is refused, and a later edit saves.
- `adding_allowed_versions_should_not_make_the_profile_unsaveable`: once a copy would not fit it is refused, and nothing is added. Saving still works, and the file on disk has as many versions as the app.

`fits_in_file_agrees_with_what_a_save_accepts` (in `pe-sidecar`) ties the check to the save's limit.

**Not done yet (stated, not hidden):**
1. Storing each distinct profile once per sidecar, and sharing it across history states. This is a file-format change, and it also deals with the deep clone of `icc_base64` per history state that the review notes. It is proposed for before custom-profile user testing, with an explicit migration.
2. Undo or redo can, in an unusual sequence, bring back an earlier profile into one version after others have grown. That is not checked. If it happens, the save fails, the queue holds it and the close gate warns, as before.
3. Retained memory with a moderate profile across repeated edits was not measured.

### R4-M2. A slow profile read could overwrite a newer choice — accepted, fixed

**Change:** each *Choose profile file* gets a token (`ProfileRequest`). The token goes with `Job::ReadProfile` and comes back in `Done::ProfileRead`, together with the current version and the version's profile at the time of the request. A result is applied only if all of these hold:
- its token is still the newest;
- the same version is current;
- that version's profile has not been changed some other way, such as a built-in choice.

Undo, redo and *Discard* drop a pending read outright. An unrelated edit, such as a rotation, does not.

**Tests:** the supplied ordering test passes. It now waits a fixed time, because the late result correctly never arrives. Four more cover a built-in choice made while a file is read, a version switch, undo, and an unrelated rotation (the profile still applies and the rotation is kept). All five return early on hosts with fewer than three threads, as the original did.

## Next

1. Run the full suite plus `review_regressions` on Windows at this commit, and record both results in the results file.
2. Then the viewer (Task 13b), as the review recommends.
3. The single-copy profile storage (R4-M1 item 1) before custom profiles reach user testing.
