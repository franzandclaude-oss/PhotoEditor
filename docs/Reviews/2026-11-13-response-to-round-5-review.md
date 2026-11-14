# Response to the round 5 reviews

**Date:** 13 November 2026
**Reviews answered:**
- the independent review, `PhotoEditor-production-readiness-review-round-5.md` (snapshot `e2d902d`, findings R5-M1 to R5-M3);
- the in-house review run alongside it, `2026-11-13-in-house-review-round-5.md` (same scope, findings IH-1 to IH-15).

**Commits:** `d2d80f3` (R5-M1), `5e9894f` (R5-M2), `ea72f73` (IH-1), `bdbec08` (IH-2), `975d192` (IH-3 to IH-6). Handover decisions 20 to 24.
**Regressions:** `crates/pe-engine/tests/review_round5.rs`, `crates/pe-app/tests/review_round5.rs` (the review's tests, unchanged, with ours appended), and new tests in `crates/pe-app/tests/persistence.rs`. The review's `pe-sidecar` test goes in with R5-M3.

## Summary

All three independent findings are accepted. **R5-M1 and R5-M2 are fixed.** **R5-M3 is accepted and not yet fixed.** As the review advises, it is scheduled before any user testing with edits files from elsewhere, together with IH-14.

Of the in-house findings, **IH-1 to IH-6 are fixed**. The two marked "Verified" (IH-1, IH-2) and the four marked "Reported" (IH-3 to IH-6) were each confirmed first by a test that failed on the code as it was. **IH-7 to IH-15** are low and not yet done; each has a disposition below.

The review's two supplied engine tests and its one application test were added unchanged and failed as reported before the fixes: the unequal-curve test with R 0.524, G 0.490 and B 0.430 against about 0.5, and the application test with `Color(Mismatch(...))`. The equal-curve control passed both before and after.

**The Windows display gate (Task 1b).** The review lists it as still needed before Task 13b. It was run on the Windows laptop on 13 November after the snapshot was sent: `Bgra8Unorm` on Vulkan, and all 62,080 pixels read back exactly, with no configuration needed. It is recorded in `2026-11-11-stage-1-results.md` (commit `6eec80e`). Both halves of Task 1b have therefore passed.

## Results

| Where | Commit | Result |
|---|---|---|
| Mac, `cargo test --workspace` | this commit | **344 passed, 0 failed, 2 ignored** (327 at the snapshot, plus 17) |
| Mac, fmt, clippy `-D warnings`, `cargo deny check licenses` | this commit | clean |
| Windows laptop, full suite and gates | `bdbec08` (R5-M1, R5-M2, IH-1, IH-2) | 336 passed, 0 failed, 2 ignored; the Mac's two extra are its macOS-only sidecar tests (recorded in the handover, `320813a`) |
| CI, Windows and macOS | `bdbec08` and `320813a` | green |
| Windows laptop, IH-3 to IH-6 | `975d192` | 341 passed, 0 failed, 2 ignored; fmt, clippy and licences pass (recorded in the handover, `32fb528`) |
| CI, Windows and macOS | `975d192` | green |
| Windows, the added read-only test | this commit | through CI only |

The real sample scans were not part of these runs' changes. The sample-dependent checks were not re-run for this response.

## Independent findings

### R5-M1. One neutral curve was used for all RGB channels — accepted, fixed (`d2d80f3`)

The diagnosis is correct. `Tables::from_profile` collapsed a neutral ramp to one luminance curve, and the pyramid applied it to all three channels.

**Change:** the linearizer now measures each channel's curve on its own. It runs a ramp of that channel with the others at zero, and reads each result as its projection onto that channel's full-value result. For a matrix/TRC profile this is exactly the channel's tone curve, so each channel is averaged in linear light. When the three curves agree to within 1e-4 of full scale, one shared set of tables is kept as before; that covers greyscale, sRGB, Adobe RGB and most profiles in use. The pyramid takes each channel's own curve (`Tables::curve(c)`) for the forward lookup and the inverse. A full floating-point copy of the scan is not made, so memory use is unchanged.

**Matrix versus LUT.** For a matrix profile the reduced levels are now exact to the table resolution. For a LUT-based profile, the per-channel ramp is still an approximation, forced to rise. This is the known limit already accepted in the plan (views below 100% only), and it is stated as such in `linearize.rs`.

**Cost:** building the tables now takes about 23 ms for an RGB profile on the Mac, up from about 10 ms (three ramps instead of one). Greyscale is unchanged at about 6 ms. This happens once per opening and per input-profile change.

**Tests:** the review's `matrix_profile_with_unequal_curves_is_averaged_in_linear_light` and its equal-curve control, unchanged. Added, as the acceptance asked: `unequal_curves_are_averaged_in_linear_light_in_8_bit`, and `unequal_curves_are_averaged_in_linear_light_at_odd_edges` (8 and 16 bit, a 1025 × 3 image, the last column, the last row, and the corner). Each output pixel is compared with the linear-light average of the source pixels it covers. Both new tests failed before the change.

### R5-M2. Opening used a fallback profile but rendering retried the stored one — accepted, fixed (`5e9894f`)

The diagnosis is correct.

**Policy chosen:** the explicit fallback, not a refusal. A scan replaced by one of the other kind is exactly the case where the user needs to see the photo in order to decide about the edits. Refusing to open it would leave nothing to decide with.

**Change:** one rule in `pe-engine`, `resolve_effective_input_profile`: use the stored choice, or `Auto` if this scan cannot use it, and report whether that happened. Opening uses it. So does the renderer, through `Renderer::effective_input_profile`, which caches the answer; tiles and the export path (`working_rows`) go through the renderer. Rebuilds and save previews take their profile from the renderer too. **The document is never changed**: the stored choice stays the user's, nothing is written at opening, and a later save keeps the stored choice. `Banner::StoredProfileUnusable` explains the fallback for as long as it lasts. A choice being *made* is still checked strictly and refused if this scan cannot use it, so the fallback applies only to stored choices.

The changed-source decision and export gate are unchanged. A replaced scan opens with its doubt, and export waits for the user's answer whatever profile is shown.

**Tests** (`pe-app/tests/review_round5.rs`): the review's `fallback_profile_used_during_open_is_also_used_by_the_renderer` (unchanged), and:
- `fallback_is_explained_and_opening_writes_nothing`: the banner is shown and the sidecar's bytes are unchanged after opening and an autosave wait;
- `fallback_works_from_grey_to_colour_too`: the opposite channel transition;
- `fallback_is_used_for_saving_and_the_stored_choice_is_kept`: after *Keep edits*, a save writes the stored choice unchanged, with a preview made with the fallback;
- `fallback_ends_once_a_usable_profile_is_chosen`;
- `fallback_with_a_read_only_edits_file_writes_nothing_and_keeps_the_export_gate`: the edits file is read-only, the photo draws, export is refused while the doubt stands, and nothing is written.

The first four failed with the fallback switched off. The last was added afterwards to cover the read-only and export-gate cases the acceptance named, and passed at once: it checks behaviour the fix already gives.

### R5-M3. The sidecar entry limit is checked after ZIP metadata allocation — accepted, not yet fixed

The diagnosis is accepted. It is scheduled, as the review advises, **before user testing with edits files from elsewhere**, together with IH-14, which is the other "memory spent on an untrusted edits file before a limit" finding.

The intended approach is to read the ZIP's end-of-central-directory record before building the archive. It gives the entry count, which is checked against the 100,000 limit, and the directory size, which is checked against a metadata budget, before `ZipArchive` is constructed. That one protected path then serves the main file, the backup, the preview and save preflight. ZIP64, duplicate names and long names, comments and extra fields will be covered, as the acceptance lists. The metadata budget is still to be agreed. The review's `pe-sidecar/tests/review_round5.rs` will go in unchanged first.

## In-house findings

### Fixed

**IH-1. A *Try again* that did not land deleted changes held over a read-only photo** (`ea72f73`, decision 22). `Carried` now records whether the open photo still holds the same changes; that is true only when the reload under way copied them. A cancelled or failed *Try again* drops the copy only then. Changes held apart from a read-only photo, or held after the photo was let go for memory, stay held with their banner. Test: `held_changes_survive_a_try_again_that_does_not_land` (cancelled and failed).

**IH-2. Discard after a held snapshot was taken back made unwritten edits look saved** (`bdbec08`, decision 23). `take_back` marks `last_saved` as never written. Discard then returns to that snapshot, which is what was opened, but leaves it unsaved, so autosave and the leave gate still treat it as unsaved. The next acknowledged save clears the mark. The same rule covers the wider cases the finding lists: a snapshot reopened with a doubt, and the `unfreeze` path, which goes through the same `reclaim_held`. Test: `discard_after_taking_back_a_held_snapshot_keeps_it_unsaved`.

**IH-3 to IH-6** (`975d192`, decision 24). The review expected one design for Discard over an in-flight or held snapshot to close IH-3 to IH-5. It does:

- **Discard returns to the newest snapshot this opening has handed to the save queue and not yet seen acknowledged, else to `last_saved`.** This is the leave gate's own rule ("edits the queue holds are not unsaved"), so Discard and the gate now agree on what "unsaved" means. What is on screen after a Discard is what will be on disk, and a second Discard changes nothing. Returning to a pending snapshot makes the photo trusted again: it was handed out trusted, and its ack will make it so, unless the scan has changed since opening. The old mechanism from decision 16, which moved the revision past the in-flight snapshot and wrote the screen after it, is removed. That also removes the untested path IH-15 points to.
- **Consequence, stated plainly.** A *Keep edits* or *Start again* answer waits the autosave's half second like any edit. Discard can take it back only within that wait; after that the queue owns it.
- **IH-5, Reload.** `Unsaved` now carries the save queue's newest snapshot for the scan (`over`) alongside the carried edits. The carried edits are laid over that snapshot instead of over the stale disk, so the new opening starts from what will be on disk, with the same lineage. Nothing of the user's is set aside as `.replaced`. If that snapshot is later handed back after failing, it is marked unwritten, as in IH-2.
- **IH-6, Close without saving.** Carried edits and held snapshots are now given up only when the window really closes (at `CloseNow`). *Cancel* during the wait gives nothing up.

Each was confirmed first by a failing test (`persistence.rs`):
- `discard_while_an_answer_is_being_saved_matches_the_disk` (IH-3; it failed with the photo left unsaved under the doubt banner);
- `a_second_discard_after_a_late_save_changes_nothing` (IH-4; the second Discard brought the edits back, 0 then 1);
- `discard_after_reloading_over_a_pending_save_matches_the_disk` (IH-5; screen 0 turns, disk 1);
- `discard_after_reloading_over_a_held_save_keeps_it_unsaved` (IH-5 together with IH-2);
- `cancelling_close_without_saving_keeps_held_saves` (IH-6; the held save had gone).

The existing `discard_after_an_overlapping_save_restores_what_was_written` still passes unchanged.

### Low items, not yet done

These are planned for the same stage, and each will be fixed or will get a recorded decision before stage 1 is signed off.

| Item | What it is | Proposed |
|---|---|---|
| IH-7 | Discarding held changes while a *Try again* carrying them is loading has no effect; they come back under the CarriedOver banner. Not silent | Refuse with `Refusal::Frozen` while such a reload is loading, like any other action on a frozen photo |
| IH-8 | `a_finished_rebuild_does_not_postpone_the_autosave` relies on a 300 ms sleep | Wait on a completion checkpoint instead, as the profile-ordering tests already do |
| IH-9 | On drop, the save queue abandons saves awaiting a retry and does not join its thread; a panic in the writer leaves `busy` set for ever | Treat a panicking write as a failure (`catch_unwind`), and finish or hold retrying saves on drop with a test. To be done before the window's close path exists (Task 13b) |
| IH-10 | The first save beside the scan sets unrelated edits in the app's folder aside as `.replaced`, although the notice said they were left alone | Decide between leaving them in place and changing the notice's sentence |
| IH-11 | `SourceStamp` equality treats "not reported" as equal (`None == None`) | Make an unreported modified time or file id never count as the same, as decision 13 already does for `PhotoState` |
| IH-12 | A scan rewritten larger during a load reports "not enough memory" | Check the file's stamp before refusing the grant, so the message says the file changed |
| IH-13 | A 64-bit FNV-1a hash of the profile bytes is the only identity for cached transforms and reduced levels | A deliberate collision needs a crafted profile and only mis-draws the user's own photo. Proposed: record as a known limit, or key the caches by the SHA-256 the project already computes |
| IH-14 | Format 2 builds the profile table and version list in full before the 1,000-version limit; duplicate table entries are accepted; the format 1 fixture is made by today's serialiser | With R5-M3: bound the table while reading, refuse duplicates, and commit a fixed format 1 file |
| IH-15 | Test gaps: decision 16's path (now replaced by decision 24, with tests); the near-black limits held only by an ignored test; two tests with tolerances on wrong premises | Tighten the two tolerances. Decide whether the near-black measurement should run in CI |

## Next

1. **Confirm CI is green on Windows at this commit**, which adds only the R5-M2 read-only test. IH-3 to IH-6 already pass on the laptop at `975d192`.
2. **Then the viewer, Task 13b**, as both reviews recommend, starting with `view/transform.rs` (decision 12).
3. **Before user testing with edits files from elsewhere:** R5-M3 with IH-14.
4. **Before stage 1 sign-off:** IH-7 to IH-13 and IH-15, fixed or decided. IH-9 comes before the window's close path.
5. **For a higher foundation score, as the review sets out:** re-run the real-scan checks with the sample set.

## Status at the stage 1 review (14 November)

Item 4 above, as found at the stage review (`docs/Reviews/2026-11-14-mac-stage-1-review.md`, section 2) and then done:

| Item | Status |
|---|---|
| IH-7 | **Fixed** (`221bc96`). Discard is refused with `Refusal::Frozen` while a reload carrying the held changes is loading. Test `discard_while_a_try_again_carries_the_held_changes_is_refused`, which failed first (Discard accepted) |
| IH-8 | **Fixed** (`fca72d3`). The test waits on `Worker::results_waiting` instead of sleeping 300 ms. Shown still to pin decision 18: with the old autosave rule put back, it times out |
| IH-9 | **Fixed** earlier (`380558b`) |
| IH-10 | **Decided by Ste, done** (`2306d00`): the behaviour stays, and the notice now says the other edits "aren't used, and will be set aside (kept, not deleted) when this photo is next saved". Test `other_edits_in_the_app_folder_are_set_aside_as_the_notice_says` (failed first on the old wording) also covers opening with other edits ignored and then saving |
| IH-11 | **Fixed** (`2e1066c`). `SourceStamp::is_same_file`: an unreported modified time or file id never counts as the same; used by every "same file?" check (`load_scan`, `hash_source`). Test `a_detail_the_system_does_not_report_never_counts_as_the_same` |
| IH-12 | **Fixed** (`2e1066c`). `load_scan` checks the stamp before refusing an undersized grant. Test `a_scan_rewritten_larger_says_it_changed_not_that_memory_ran_out`, which failed first (`TooLarge`) |
| IH-14 | **Fixed** (`dbe5dc0`), with R5-M3 below |
| IH-13 | **Decided by Ste: a known limit**, recorded on `IccProfile::hash` (`2306d00`). It needs a crafted profile the user loads; the worst outcome is wrong colours on screen, and no file is changed |
| IH-15 | **Fixed** (`378207b`): `table_path_keeps_flat_areas` now allows one step (measured exact on the Mac, was 48); `quick_preview_is_small_rgba` requires a grey preview's channels to be equal. Decision 16's path was replaced by decision 24, which has tests. **Decided:** the near-black measurement stays an ignored test, run by hand at each stage review on each machine, since CI is now run only by hand; at this review it was run on the Mac and matched the Task 5 table exactly |

Every item of point 4 is now fixed or decided. All four gates pass on the Mac at `2306d00` (485 passed, 0 failed, 2 ignored), and the golden renders and all 21 samples pass in release.

### R5-M3 and IH-14, fixed before the acceptance review (14 November)

Ste asked for these before the independent stage 1 review, since the verification called them acceptance work.

**R5-M3** (`68b372d`): `container::check` (`crates/pe-sidecar/src/container.rs`) runs before the zip reader on every read: through `parse` (so the main file, the backup, and save's preflight through `load_main_only`) and in `load_preview`.

- It reads the end record from a bounded tail and follows a ZIP64 locator when there is one; the writer uses ZIP64 past 65,535 entries, so `MAX_ZIP_ENTRIES` stays at 100,000.
- It checks every number before using it to seek or to size a buffer.
- It requires:
  - at most 100,000 entries;
  - a central directory of at most `MAX_CENTRAL_DIRECTORY_BYTES`;
  - one disk;
  - classic fields either saturated or equal to the ZIP64 ones;
  - the directory to end exactly where the end records begin, and the end record to end at the end of the file;
  - exactly the declared number of records, walked within the directory's bytes, so a small declared count cannot hide more;
  - names of at most 512 bytes, none twice.
- `has_duplicate_names()` is also checked after the reader is built.

**The metadata budget, the number left "to be agreed": 16 MiB**, the same as the other limits. 100,000 entries named like `heals/<32 hex digits>.png` take under 10 MiB.

The review's test is in `crates/pe-sidecar/tests/review_round5.rs`, unchanged. It failed first at 43,200,144 bytes, as reported. The largest allocation before refusal is now **65,557 bytes**: the tail that is searched for the end record.

New tests:

- a saved container passes;
- each of these is refused: forged counts, sizes and offsets; a duplicated name (also through `load_main_only` and `load_preview`); an overlong name; an over-budget directory; trailing bytes;
- a 70,000-entry ZIP64 container within the limits passes.

With the check switched off, the five refusal tests fail.

**IH-14** (`dbe5dc0`):

- `versions` and `profiles` are read through a bounded list reader that stops at 1,000; `supersedes` stops at the new `MAX_SUPERSEDES` (1,000), which `validate` also checks. Format 1 is read through the same fields.
- A profile stored twice in the table is refused.
- *Start again* lets the oldest replaced lineage go when the list is full, so it can never make edits that can't be saved.
- `tests/list_limits.rs` (its own binary, since it watches every allocation) failed first for all three lists: one allocation of 67 MB, 101 MB and 46 MB from 7.5 to 8.4 MB files. The largest allocation is now the JSON buffer itself (8, 8 and 16 MiB).
- The fixed format 1 file asked for, `tests/data/format1_custom_profile.pedit`, was written by the code at `6342870`, the commit before format 2, with a custom profile in two of its three versions. It loads with every field as written and saves as format 2 with one table entry.

All four gates pass on the Mac at `dbe5dc0`: **496 passed, 0 failed, 2 ignored**. The golden renders and all 21 samples pass in release.
