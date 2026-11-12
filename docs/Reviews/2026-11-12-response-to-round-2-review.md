# Response to the Round 2 Production-Readiness Review

**Date:** 12 November 2026
**Responds to:** `PhotoEditor-production-readiness-review-round-2.md`
**Plain-English version:** `2026-11-12-response-to-round-2-review-PLAIN.md`

## Summary

All eight round 2 findings were checked against the plan and all eight are accepted. So are the reviewer's three corrections to our round 1 response (the macOS explanation, the strength of the fingerprint claim, and the statement about values above one). Nothing is contested this time.

| | Count | Findings |
|---|---|---|
| Accepted and fixed | 8 | R2-B1, R2-B2, R2-B3, R2-B4, R2-B5, R2-M1, R2-M2, R2-M3 |
| Corrections to our earlier response, accepted | 3 | macOS rename explanation; fingerprint "full guarantee"; "ICC cannot produce values above 1" |
| Rejected | 0 | |

**The recommended next step is adopted.** The plan now has a first milestone, *open → edit → save → close → reopen*, built headless before the viewer, with the round 2 verification scenarios as its acceptance tests on both platforms. The viewer is not started until they pass and the results are recorded.

**A note on how these were fixed.** The round 2 findings were, as the review says, between components the round 1 revision had added. Adding more rules between those components would have invited a third set. Wherever possible this revision removes the seam instead:

- the save has **no preparation stage** any more, so there is nothing for the close and reopen barriers to miss (R2-B1);
- the queue **does not compare revisions** at all, so there is no revision scope to get wrong (R2-B2);
- a rebuild **never changes the document** and reads no file, so its failure has nothing to roll back (R2-B3);
- memory is counted by **one ledger at the point of allocation**, not by each component reporting what it holds (R2-B4);
- the baseline hash is **part of the first save**, not a separate job that can be cancelled (R2-B5);
- fallback is **decided inside one save request**, not by re-enqueueing a second one (R2-M1);
- every rule about *what happens when* (save, leave, close, reload, rebuild, memory) now lives in **one window-free object, `Session`**, which the app is a thin shell over and which the milestone tests drive directly. The tests therefore run the app's own decision code, which answers the point in R2-B1 that our close test had bypassed the stage it was meant to test.

**In-house adversarial checks were run on this revision before sending it,** looking specifically for the kind of gap the last two reviews found. The first pass found twelve, all in the new material. The fixes for those were read again, and that pass found nine more, in the paths the fixes had added. A third pass confirmed those closed and found five more, again in the newest text. All twenty-six are closed in this same revision, the later sets mostly by removing mechanisms; they are listed in the plan under "Found by the in-house checks of the round 2 revision" and summarised at the end of this response. We mention it because it bears on how much weight the paper can carry: see "Where we would point the next review".

No code exists yet. Nothing below has been run, except the colour figure in R2-M2, which we recomputed by hand and which agrees with the reviewer's.

## Revised documents

| Document | What changed |
|---|---|
| `2026-11-11-stage-1-foundation.md` | New "First milestone" section. Task 6 and Task 14 rewritten (Task 14 now centres on `Session`). Changes in Global Constraints, Review Focus (items 12–18), Tasks 3, 5, 9, 11, 12, 13a, 16 and 17. New "Coverage of the round 2 review" table. Known limits reworded. Changes are marked with their finding number, for example *(R2-B2)*. |
| `2026-11-11-photo-editor-design.md` | Sections 4.4 and 5.1, wording marked R2. None of the 18 user-approved calls changed. |

## Blockers

### R2-B1. Close and reopen barriers exclude saves still preparing their preview — accepted

**Checked:** the snapshot was taken on the UI thread but only enqueued after the worker rendered its preview; `is_idle()` and `is_pending()` looked at the queue alone. Confirmed, and confirmed that our own close test skipped the stage by handing the queue a ready request.

**Change (Task 14 "Saving"):**
- `SaveQueue::submit` takes ownership of the complete snapshot **on the calling thread, before it returns**. There is no state between "the app has decided to save" and "the queue owns it".
- The preview is no longer prepared beforehand. The request carries a `PreviewSource`: a shared reference to the smallest reduced level (at most 512 px a side, about 1.5 MB) and the input profile. The **writer thread** renders and encodes the preview as part of the write (`render_preview`, Task 9). A preview that fails, or is absent, is omitted; it can never delay or block a save.
- `is_idle()` therefore covers everything from the decision to save to the bytes on disk: waiting, baseline hashing, preview, writing, retries, held failures.
- Reopening no longer waits on the queue. `SaveQueue::latest_unsaved(scan)` is passed into the load, and `PhotoState::open` uses it **instead of** the disk when present. A → B → A with A's write blocked reopens A's latest edits.
- The same gate (`may_leave`) is applied on every path that can drop an open photo, and the outgoing photo is **frozen** from the moment it passes the gate until the next one lands, so nothing can be edited after the save was handed over and then dropped.

**Tests:** `submit_owns_the_snapshot_before_returning`, `close_waits_for_everything_the_save_needs` (the writer is blocked inside the preview step), `reopen_uses_the_unsaved_snapshot_not_the_disk`, `preview_failure_does_not_stop_the_save`.

### R2-B2. Save ordering compares revisions whose scope ends when a photo is closed — accepted

**Checked:** the queue dropped a request whose revision was lower than one already written for the same path, and revisions restart when a photo is reopened. The reviewer's sequence (save 10, reopen, edit once, revision 1 rejected) is permitted by what we wrote. Confirmed.

**Change (Task 14 "Saving"):**
- Ordering identity and acknowledgement identity are now separate.
- **Ordering:** the queue assigns its own sequence number at `submit`, from one counter that lasts the life of the process. It never looks at `revision` or `PhotoId` to decide order. Per scan it holds at most one waiting request; a new one replaces it. All submissions come from the one UI thread and each is the complete state, so submission order is the truth. The queue keeps **no per-scan state after a write is acknowledged**, so there is nothing to retire and nothing left to mis-compare on a later opening.
- **Acknowledgement:** an ack echoes `PhotoId` and `revision`. `PhotoId` is the unique token of the load that opened the photo, so it is the epoch the review asks for. `PhotoState::acknowledge` ignores any ack that is not for its own `PhotoId`, and compares revisions only within it.
- **Late results from an old opening:** there are no preparation results any more (R2-B1). What can still arrive late is an old opening's *ack*, which is ignored, or an old opening's *request* still waiting, which is replaced by the new opening's first submit or, if already being written, is followed by it in sequence order.

**Tests:** `first_edit_after_reopening_is_saved`, `ack_from_a_previous_opening_is_ignored`, `saves_for_one_scan_run_in_submission_order`.

### R2-B3. Failed rebuilds do not define a safe rollback — accepted

**Checked:** "undoes the edit that asked for it" was an unconditional history undo; with a rotation made during the rebuild it would remove the rotation and keep the failed profile. The submission rule compared only against the displayed key, so a rotation mid-rebuild restarted identical work. Both confirmed.

**Change (Task 6, Task 9, Task 14 "Rebuilding"):** of the two routes the review offers, we took neither a staged change nor a rollback, because a closer look showed the rebuild does not need to touch the document at all:

- Level 0 is the scan's own numbers and does not depend on the input profile; every tile is converted with the profile in the current document. So after a profile change, **100% view and export are correct immediately**. The only stale thing is the reduced levels used below 100%, which were averaged in the old profile's linear light.
- The rebuild is therefore a refresh of derived data. It is now done **from level 0 in memory** (`build_reduced`): it reads no file, shares level 0 with the open photo, and can fail only by cancellation or by the memory ledger refusing.
- The profile change itself is an ordinary committed edit. A choice that cannot be used (wrong kind of profile, unreadable file) is refused **before** it becomes an edit.
- A rebuild result, success or failure, **never changes the document, the histories, the revision or the selected version**. On failure a banner says the zoomed-out view may be very slightly off and offers *Try again*. There is nothing to undo.
- `RebuildState` keeps three keys apart: `displayed`, `wanted` (from the current document of the current version) and `requested` (with a `RebuildId`). A rotation leaves `wanted` unchanged, so nothing restarts. A result is acted on only if its `RebuildId` is the current request's and its photo is the open one; an obsolete failure can touch nothing. A failed key is not retried automatically, and the failure is forgotten when the user moves off that key.
- The tile cache key now includes which reduced levels a tile was read from, so tiles drawn from the old levels during a rebuild cannot be served after the swap.

This also satisfies the condition attached to approving the dependency key: the rebuild's source is the same level-0 buffer as the open photo by construction, and its only other inputs are the two things in the key.

**Tests:** `rebuild_action_table`, `failed_rebuild_changes_nothing_else` (rotate during a rebuild, then fail it), `rebuild_result_after_a_version_switch`, `obsolete_rebuild_results_are_ignored` (failure and success of a superseded request), `rotation_during_a_rebuild_does_not_restart_it`, `tiles_from_old_reduced_levels_are_not_reused`, `rebuild_reads_no_file`.

### R2-B4. Queued exports can retain more scans than the memory model counts — accepted

**Checked:** each queued export owned a renderer and scan; a rebuild made a new full scan; the queue rule compared photo identity, not the allocation held; admission counted the open photo and the running export only. The 3.08 GiB figure for nine snapshots of the 5400 × 6800 fixture is right. `ReleaseCurrent` was a message, not a barrier. All confirmed.

**Change (Task 6, Task 13a, Task 16):**
- **One ledger.** `ScanMemory` counts every whole-image buffer in the process: each level-0 raster, IR raster, reduced level, and the whole-image JPEG export buffer. A buffer is allocated only after `reserve` succeeds and returns its bytes only when it is actually dropped. The count does not depend on any component reporting what it holds, so a queued export, a rebuild and a tile in flight are all counted without special rules.
- **Shared, not copied.** `Scan` holds level 0, the reduced levels and the IR page by reference. A rebuild shares level 0. An export holds `scan.level0_only()`. Level 0 does not change with the profile, so any number of queued exports of one photo, across any number of rebuilds, hold **one** buffer. Exports of a second photo cannot queue. The reviewer's sequence now retains one level 0 instead of nine scans.
- **Granted once, up front.** A load asks the ledger for everything it needs (`scan_bytes_needed`) in one reservation before allocating anything, and carves its buffers out of that grant. It can never be refused part-way with memory in hand. A scan bigger than the whole budget fails at once without disturbing the open photo.
- **Exports queue only within one opening.** Queueing is by `PhotoId`, so reopening a file while its export runs cannot add a second level 0 to the export queue.
- **Release is confirmed by the ledger.** When a load is refused it tells the app (`NeedsMemory`) and then waits **on the ledger**, retrying the reservation, and allocates only when one succeeds. The app's reply is not trusted; memory is free when the ledger says so. If it does not come free in 5 seconds the load fails with a plain message and the previous photo is reopened.

**Tests:** `ledger_counts_and_releases`, `queued_exports_across_rebuilds_hold_one_level0` (the review's sequence, asserting one allocation and the ledger total), `load_waits_until_memory_is_really_free` (the app's reaction is delayed and nothing is allocated meanwhile), `load_gives_up_if_memory_is_never_freed`, `tile_in_flight_delays_release_not_correctness`, `reserve_refuses_past_the_budget`, `grant_is_all_or_nothing`, `reopening_does_not_multiply_level0`.

### R2-B5. Background verification can overwrite the edits being checked — accepted

**Checked, all three parts:**
1. With a matching fingerprint and a different modified time, the photo opened with its edits and autosave ran normally while the hash was still being computed. After a few saves neither the sidecar nor its backup held the pre-check state. Confirmed.
2. `FirstHash` was treated as a match, and the first hash was a background job cancelled by closing the photo. A later change in an unsampled region with a new timestamp would become the accepted baseline. Confirmed; and it was outside the residual we stated.
3. "One snapshot" claimed more than length-plus-modified-time on a reopened path can show, and our residual wrongly implied deliberate timestamp restoration was needed. Confirmed.

**Change (Task 6 "Fingerprint" and "One opened source"; Task 14 "Is this still the same scan?"):**
- **Explicit state.** `ScanMatch` is `Trusted`, `Checking` or `Unconfirmed(reason)`. One gate, `may_persist()`, is true only for `Trusted`. While it is false, edits are kept in memory, **no save is submitted** (so the sidecar and its backup stay byte-for-byte as they were), and export is disabled. The state changes only when the hash confirms the scan or the user answers. **Every outcome of the background check leaves `Checking`** (equal, different, the file changed, the read failed), and every banner offers *Discard my changes* when there are any, so the user can never be left unable to leave or close. *Start again* keeps the old sidecar and its backup under a new name; nothing is deleted. No instruction to do so travels with the save: *Start again* gives the new edits a new `lineage` id, and `save` itself keeps aside any file of a different lineage (or a damaged one) that it is about to replace. So it cannot be dropped when a request is replaced, fails or the photo is reopened, and it cannot be applied twice.
- **A missing baseline is never a match.** A sidecar with a matching fingerprint and no whole-file hash opens as `Unconfirmed(NoBaseline)`.
- **The baseline cannot be skipped.** The whole-file hash is computed by the writer as part of the **first save** for a scan, so every sidecar this app writes has one. It is not a separate job, so leaving the photo cannot cancel it, and the close barrier already covers it.
- **Bound to the opened source.** The open sequence opens the scan once and reads the header, the fingerprint and the pixels through that one handle; a file swapped in by rename cannot be mixed with the one opened. `hash_source` compares file identity, length and modified time with the loaded file's stamp before the first block and after the last, and reports `SourceChanged` otherwise; a first save that hits this writes nothing.
- **Described as what it is.** The plan now calls acceptance on fingerprint plus modified time a heuristic, and the known limits state the residual without the "deliberate" qualifier, citing coarse timestamp resolution. We have also withdrawn the "full guarantee" wording from round 1; the reviewer's description of the policy as "an explicitly limited fast-open policy" is the accurate one.

**Tests:** `open_decision_order`, `every_check_result_leaves_checking`, `start_again_survives_everything`, `nothing_is_written_while_checking` (ten edit and debounce cycles with the hash held back, then a mismatch), `missing_baseline_is_never_a_match`, `baseline_is_written_with_the_first_save`, `changed_unsampled_region_is_caught_on_reopen`, `source_changed_before_first_save`, `replaced_file_is_not_mixed`, `in_place_change_during_load_is_reported`, `hash_source_is_bound_to_its_source`, `export_is_blocked_unless_trusted`.

**A cost to be aware of:** the first save for each scan now includes hashing the file (about 300 MB at most). It happens on the writer thread, not the UI, but closing straight after a first edit waits for it. Task 17 measures it on the laptop.

## Moderate improvements

### R2-M1. Fallback saving needs a complete state transition — accepted

**Checked:** the failed request for the scan's folder stayed in the queue, a second request was enqueued for the fallback path, and acks for "a different path" were deliberately ignored. A successful fallback save could leave the photo dirty and the queue never idle. Confirmed.

**Change (Task 14 "Saving"; Task 12):** the queue is keyed by the **scan**, not by a sidecar path. Where the sidecar goes is decided by the writer inside the one request: the scan's folder first, and the fallback folder if that folder cannot be written. One request, one slot, one ack, which reports where it was saved. Nothing is re-enqueued and no failed entry is left behind. The fallback file is named from the scan's **path and** fingerprint, so it belongs to one file in one place: a copy of the scan elsewhere does not pick it up, and two identical scans do not share one. A later save that succeeds beside the scan renames that scan's fallback file aside; it is never deleted. If both are ever found, `choose_edits` (a pure function with a table in Task 14) decides: one that `supersedes` the other's `lineage` wins; the same lineage → the higher `save_count`; unrelated → the one beside the scan, with a notice, and the other left untouched. `save_count` is never compared between unrelated files.

**Tests:** `fallback_is_one_logical_save` (read-only folder → fallback → idle and clean → reopen loads the fallback edits), `return_to_the_scan_folder_retires_the_fallback`, `fallback_belongs_to_one_path`, `choose_edits_table`, `start_again_in_an_unwritable_folder`.

### R2-M2. Colour tests leave gaps — accepted, and our statement was wrong

**Checked:** the sweep covered 0–1023 while promising to report errors above 1023, which it could not see. And we wrote that an ICC conversion cannot produce values above one. We recomputed AP0 green → linear ProPhoto with a Bradford adaptation and get `[-0.16857, 1.08315, 0.00998]`, the reviewer's figure. The statement was wrong.

**Change (Task 5):**
- The measurement sweeps **all** 65,536 values of the channel under each surrounding-channel case, on **both** platforms, and the resulting threshold and bound are committed as named constants with the measured figures beside them.
- `working_space_keeps_out_of_range_values` now asserts the value above, so both a negative and an above-one component must survive. The incorrect sentence is removed and the correction is noted in place.
- `resizer_keeps_overshoot` stays as a separate check of the resizer only.

### R2-M3. Export dimensions need validation and memory admission — accepted

**Checked:** nothing limited a requested export size. `LongEdgePx(0)`, non-finite or negative print values, a short side rounding to zero and very large sizes all reached `output_pixels` and `Resizer::new`, which could not fail; presets were a second way in; JPEG export allocated the whole output regardless of size. Confirmed. This gap predates the round 1 revision.

**Change (Task 11, Task 16):**
- `resolve_export` is the single gate: finite positive print values within bounds, non-zero sides, maximum side and pixel count, checked arithmetic, JPEG's 65,535 limit, quality range. It runs in the dialog, when an export is queued, and first thing in `export`, before a temporary file is created or the destination touched. Everything downstream takes its result.
- `output_pixels` and `Resizer::new` return errors instead of assuming valid input.
- The JPEG whole-image buffer is reserved in the memory ledger before it is allocated.
- Preset files that fail validation are not loaded, and an invalid preset cannot be saved.

**Tests:** `export_size_validation` (zero, negative, NaN, infinity, extreme aspect ratio, over the limits, JPEG over 65,535, bad quality; each with no temporary file and the destination unchanged), `oversized_jpeg_is_refused_before_allocation` (a small scan requested as a 1.2 GB JPEG), `malformed_presets_are_dropped`.

## The reviewer's notes on round 1 items

| Note | What we did |
|---|---|
| **macOS export residual:** a link at the destination is not an overwrite mechanism; remove the unmeasured timing claim; state the assumptions. | Accepted; our explanation was wrong. Task 11 "Protecting the original" is rewritten: a rename replaces the directory entry, not what it points at, so a symbolic or hard link at the destination cannot reach the scan. The "well under a millisecond" claim is removed. The supported assumption (no other program renaming the scan, the destination or their folders during an export) is stated, and what happens outside it is listed under known limits. Test: `link_at_destination_does_not_reach_the_scan`. |
| **Backup recovery:** use a main-only validation, not fallback-loading success. | `load_main_only` added and named as the only thing `save` may use for that decision. Test: `main_only_does_not_see_the_backup`. |
| **Input limits:** verify checks precede allocation in the real decoder. | Added `hostile_headers_allocate_almost_nothing`, which opens the hostile headers under a counting allocator and asserts the peak stays under 1 MiB. |
| **Rebuild acceptance by key:** approved if the key covers the source snapshot and all inputs. | See R2-B3: the source is the same buffer by construction. |
| **Switching without waiting for the disk:** approved once the save is registered before preview work. | See R2-B1: registration is synchronous and there is no preview work before it. |

## What the in-house checks found

Before sending, this revision was read adversarially in-house, three times, for gaps between components. The first pass found twelve, all in material this revision had just added or changed. The fixes were read again and nine more were found, in the paths those fixes had introduced. A third pass found five more in the fixes for those. This is the same pattern as rounds 1 and 2. All twenty-six are closed in the plan and each has a test. **The text changed by the third set of fixes has not itself been re-read by anyone but its author**, and on this history it should be assumed to contain something. Grouped:

| Gap found | Closed by |
|---|---|
| The background check could end without a result, leaving an edited photo that could not be left or closed | Every result leaves `Checking`; *Discard my changes* on every banner |
| A locked sidecar, a damaged one with no backup, or a main file missing beside an intact backup, was treated as absent (and the first then overwritten) | `load` returns an I/O error without trying the backup; `save` never replaces a file it cannot read; a missing main file with a backup is recovered; a decision is required for a damaged file |
| "Set the old file aside" was an instruction attached to a save: it could be dropped, applied twice, applied before a write that then failed, or be impossible in an unwritable folder | The instruction no longer exists. `save` keeps aside any file of a different `lineage` that it is about to replace; `supersedes` covers the unwritable folder |
| The fallback file was keyed by fingerprint alone, compared by counter with unrelated files, and deleted | Keyed by path and fingerprint; `lineage` and `supersedes`; renamed aside, never deleted |
| A newer-format file with an older backup could open writable and be replaced | The format version is read first; a newer file is never bypassed or replaced |
| Edits made during the 2 to 6 seconds after asking to switch photo were dropped | The outgoing photo is frozen; one gate on every path that drops a photo's state |
| *Reload* with unsaved changes was blocked by that gate, or brought the changes back trusted without asking, or lost them if the reload failed | A reload drops nothing, so it does not go through the gate; carried changes always arrive needing an answer; `Session` holds a copy until the reopened photo is installed |
| A save refused because the file had changed was retried for ever, or handed back to a photo that did not know it now held the only copy | Never retried; the open photo is made dirty when it takes the snapshot back |
| *Close without saving* did not say what happened to healthy saves still waiting | It gives up three named things; everything else is still written |
| Keeping a damaged main file aside also moved its good backup away, undoing the round 1 B2 fix; a retried save made a new copy each time | A backup of the lineage being saved is never moved; an identical copy is not made twice |
| A refused save was handed back to a photo that was frozen and about to be dropped; a held snapshot reopened as trusted left nothing to click; carried changes landing on a locked edits file could be dropped | A frozen photo counts as not open; a reopened photo takes a held snapshot over; carried changes stay in `Session`'s slot until they can be installed or the user discards them |
| A load could be refused memory after allocating part of what it needed | One grant up front |
| Reopening a file while its export ran made a second level 0 | Exports queue only within one `PhotoId`; closing asks about running exports |
| The tile cache keyed pixels by the heuristic fingerprint and was emptied before a load that might fail | Keyed by a per-load id; emptied when the load is accepted |
| A failed rebuild was remembered for ever | Forgotten when the user leaves that key |
| The milestone tests would have re-implemented the app's glue | `Session` |

The full table, with tests, is in the plan.

## Where we would point the next review

Five readings (two outside, three in-house) have each found real gaps in whatever the previous revision added. We take that as evidence that this part of the design cannot be made reliably correct on paper, and that the reviewer's recommendation is the right one: the first milestone is designed to be the thing reviewed next, as working code for open → edit → save → close → reopen with recorded results on both platforms. If a further look at the paper is made first, these are the places we are least able to check ourselves without running code:

1. `Session` as a whole (Task 14): it is new in this revision and now holds every ordering rule.
2. Reopening from unsaved state: the queue's snapshot, or changes carried over a *Reload*.
3. Task 12's `save`, which gained a step (`KeepAside`) in this revision.
4. The states in which a photo cannot be saved (`Checking`, `Unconfirmed`, read-only) and how leaving and closing behave in each.
5. The memory ledger's wait when a load is refused, and what else might hold memory during it.
