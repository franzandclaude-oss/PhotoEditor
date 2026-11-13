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

---

## Follow-up: verification of this response

**Verification:** `PhotoEditor-round-4-response-verification.md` (commit `f59faab`). It closed R4-B1 and R4-B2 for the Mac, and left R4-M1 and R4-M2 partly open, with two probes. Both are accepted. Both probes were appended to `review_regressions.rs`, and both failed here before the fixes.

**R4-M2, deleted version.** Correct: the guard held a list position, not a version. *Change:* `Session::act` now records the current version and the number of versions before every action. If either has changed afterwards, a pending profile read is dropped. That covers add, delete and switch, and only when the change was accepted, so a refused *Add version* leaves the read alone. The probe `response_probe_deleted_version_does_not_receive_an_old_profile` passes unchanged.

**R4-M1, undo.** Correct, and already listed above as not done. *Change:* `PhotoState::undo` and `redo` now return `Result<bool, TooLarge>`. They step the history, check `fits_in_file`, and step back if it fails, leaving the cursor and `revision` as they were. The session shows `Refusal::TooLarge`. The probe is adapted to that refusal: the undo is refused, the version keeps its automatic profile, and a later edit saves.

**Test timing.** The profile-ordering tests no longer wait a fixed 300 ms. `Session::profile_results()` (test-only) counts profile reads that have come back, whether used or not. The tests wait until it rises, then check that the late result was ignored.

**Results on this Mac:** 318 passed, 0 failed, 2 ignored. Clippy and fmt are clean. **Windows is still to be run at this commit.**

**Still open:** sharing profile data between history states in memory, which the verification notes need not wait for the format change; storing each profile once per sidecar; and measuring retained memory. All three are to be done before custom-profile user testing. A redo-specific size test was not added; `redo` uses the same check as `undo`.

---

## Second follow-up: verification of `1f94e57`

**Verification:** `PhotoEditor-round-4-latest-fix-verification.md`. It confirmed the deleted-version and undo fixes, and added a redo check, which passes. One remaining R4-M2 case is accepted: Adobe RGB, then back to Auto, while a file is read. The value at completion equals the value at the request, so the old read applied.

**Change:** `Session::act` now drops a pending profile read after any accepted action that changes the current version's `input_profile`, even if a later action changes it back, as well as on a version change. It compares the document before and after through a cheap `Arc` clone. An unrelated edit, such as a rotation, still leaves the read in place (`an_unrelated_edit_neither_drops_a_profile_read_nor_is_lost_to_it`).

**Tests:** both of the verification's checks were appended unchanged: `final_probe_built_in_choices_invalidate_an_earlier_file_read` (failed before the change, passes now) and `final_probe_redo_refuses_an_oversized_state_and_saving_continues` (passes).

**Results on this Mac:** 320 passed, 0 failed, 2 ignored. Clippy and fmt are clean. **Windows is still to be run.** The profile-memory work is still open, as before.

---

## Profile memory (R4-M1, the memory part)

**Change:** `InputProfileChoice::Custom::icc_base64` is now `Arc<str>` (serde `rc`). Cloning a document, which happens on every edit, every undo step, every version copy and every save snapshot, now shares the profile instead of copying it. The file format is unchanged: it is still written and read as a plain string. Loading a sidecar calls `Sidecar::share_profiles`, so versions that hold the same profile share one copy from the moment it is read.

**Measured:** `a_custom_profile_is_kept_once_however_many_edits_and_versions` uses a 1 MiB profile (1.4 MB as base64) with 5 versions and 286 undo steps. All of them hold **one** copy of the profile. Before this change, each edit deep-copied the string into its undo step, so the first 200 edits alone kept about 280 MB. `a_profile_used_by_several_versions_is_one_copy_once_loaded` (in `pe-sidecar`) checks sharing after a load, and that the loaded edits equal what was saved.

**Still open:** the file still stores the profile once per version. The size refusals keep that safe: nothing unsaveable is accepted, including through undo and redo. Storing each profile once per file would let more versions fit. It needs a format version and a migration, and is left as a separate decision.

**Results on this Mac:** 322 passed, 0 failed, 2 ignored. Clippy and fmt are clean. Windows is still to be run.

---

## Windows CI, and storing each profile once per file

**Windows CI.** The three pushes after `f59faab` failed on Windows only: a save timed out in two of the R4 tests. The cause was in the app, not the disk. Any background job finishing (a rebuild, a check, a profile read) restarted the autosave's half-second wait as if the user had edited, so a slow rebuild finishing as a save fell due pushed it back. In the tests, whose clock does not move while they wait, the save never came. The wait now restarts only for a new edit (`6342870`, pinned by `a_finished_rebuild_does_not_postpone_the_autosave`). Reproduced on the Mac under load before the fix (about one run in ten); none in 30 loaded runs after it. CI is green on both systems.

**Format 2 (R4-M1, the durable part).** `FORMAT_VERSION` is now 2. `edit.json` holds a `profiles` table of distinct custom profiles; a version that uses one stores its place in the table (`profile`) and an empty `icc_base64`. In memory nothing changes. Reading format 2 is strict, and each of these makes the file `Corrupt`: a reference outside the table, a table entry no version uses, a custom profile with no reference, a reference from a version without a custom profile, or a profile held in the version as well as the table. Table entries are then checked as profiles by `validate`, as before. Format 1 files are read straight into their own shape (`migrate::read_older`) and are written as format 2 at their next save; the backup made by that save is the format 1 file, which still loads. The general JSON-tree upgrade path is removed.

**Consequence for the R4 size tests.** Copies of one version can no longer make the file too large. `adding_allowed_versions_should_not_make_the_profile_unsaveable` asked for a refusal that cannot now happen, so it was rewritten: 13 versions of a 1 MiB profile are all accepted, saved, and the file is under 2 MiB. The two probe tests (undo and redo) now give each version a *different* 1 MiB profile, so twelve still exceed the limit and the refusals are still tested.

**New tests** (`pe-sidecar`): `each_distinct_profile_is_stored_once`, `many_versions_of_one_large_profile_now_fit`, `a_format_1_file_still_loads_and_is_saved_as_format_2`, `a_damaged_profile_table_is_refused` (six kinds of damage, each against a file that loads undamaged).

**Results on this Mac:** 327 passed, 0 failed, 2 ignored. Clippy, fmt and the licence check are clean. CI is green on Windows and the Mac for this change (run 43439184061).
