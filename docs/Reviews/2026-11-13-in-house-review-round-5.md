# In-house review alongside round 5 (13 November 2026)

**This is an in-house review, not the independent one.** The independent round 5 review is `PhotoEditor-production-readiness-review-round-5.md` (findings R5-M1 to R5-M3). This one was run on the Windows PC on 13 November, at commit `6eec80e` (the same code as the round 5 snapshot `e2d902d`; only documents differ), by four read-only reviewer sessions working in parallel, over the same scope as the round 5 brief: Tasks 5 and 6 (colour, scan loading), Task 14's non-visual part (decisions 13–17), the autosave fix (decision 18) and sidecar format 2 (decision 19). Nothing was built or run by the reviewers and no code was changed.

Findings are labelled **IH-n** so they cannot be confused with the R5 ones. Each says how far it has been checked:

- **Verified**: Billy read the cited code path end to end and confirmed the sequence.
- **Reported**: a reviewer traced it, but it has not been re-checked. **Confirm against the code before fixing**, ideally by writing the failing test first.

The two reviews found different things: no IH finding duplicates an R5 one, and the independent review did not report IH-1 or IH-2. IH-14 touches the same area as R5-M3 (memory spent on an untrusted edits file before a limit is checked) but at a different place.

## Recommended fix order (with the R5 findings)

1. **Before Task 13b:** R5-M1, R5-M2, **IH-1, IH-2**.
2. **Same round, after confirming them:** IH-3, IH-4, IH-5 (the "Discard while a save is on its way" group; one design for Discard over an in-flight or held snapshot will probably close all three, together with IH-7), IH-6.
3. **Before user testing with edits files from elsewhere:** R5-M3, with IH-14.
4. **Low items:** fix in the same round where cheap, or record a decision not to.

## High

### IH-1: a cancelled or failed "Try again" over a read-only photo deletes the held changes. Verified.

`session.rs` `load_did_not_land` (about line 1215): when a load does not land and a photo is still open, `if loading.reload { self.carried = None; }`. That assumes the open photo still holds the changes. It does not when the previous reload landed **read-only**: `install` keeps carried changes only in `self.carried` over a read-only photo ("they stay here").

Sequence: photo A has unsaved edits; its edits file is held by another program; Reload → A reopens read-only with the "being held" banner, the changes only in `carried`. Try again (Reload): `reload()` sees `carried` is already set, makes no new copy, starts a load with `reload = true`. The user cancels, or the load fails (scan moved, mid-rewrite) → `carried = None`, the photo unfreezes. The only copy of the changes is gone, no question asked; the banner disappears and the close gate no longer asks.

Tests `carried_changes_meet_a_locked_edits_file` and `carried_changes_survive_a_failed_reload` cover only a retry that succeeds. Fix direction: clear `carried` only when the open photo itself still holds those edits (not read-only), i.e. when this reload created the copy.

### IH-2: after a held snapshot is taken back, Discard makes unwritten edits look saved. Verified.

`session.rs` `reclaim_held`, not-dirty branch → `PhotoState::take_back` (`photo_state.rs` about line 861), which only does `revision += 1`. A photo opened `FromQueue` has `last_saved` set to the queued snapshot, which never reached the disk. `discard_unsaved` rewinds to `saved_revision` and rebuilds from `last_saved`, so the photo shows those edits as clean while neither the queue nor the disk has them.

Sequence: edit A, open B; A's save fails until it is held (disk full). Reopen A: it opens `FromQueue`, `reclaim_held` takes the snapshot out of the queue (dirty, autosave armed). Discard within the 0.5 s autosave wait → not dirty, still showing the edits. Open another photo: the gate says yes and the edits are lost; reopening shows the old disk state. Wider case: if the reopened snapshot is not Trusted (held for `SourceChanged`, reopened with a doubt), autosave never submits, so a Discard at any time does the same. Also reachable through `unfreeze` when a frozen `FromQueue` photo's snapshot fails and the load is cancelled.

`held_snapshot_is_taken_over_on_reopen` never discards. Fix direction: when a photo takes back a snapshot it was opened from, `last_saved` (and what Discard returns to) must be what is really on disk, or Discard must count the taken-back snapshot as unsaved.

## Medium

### IH-3: Discard while a *Keep edits* or *Start again* save is on its way: the discarded state is still written. Reported (two reviewers).

`session.rs` `discard` (about line 826) with `photo_state.rs` `discard_unsaved` and `acknowledge`. Decision 16 moves `revision` past the in-flight snapshot "so what is on screen is written after it". But `discard_unsaved` sets `scan_match = base_match` (not Trusted), so nothing on screen may be written, while the in-flight snapshot (the answer just taken back) is. Sequence: open with a `HashDiffers` doubt → Start again → the fresh edits are submitted and hashing takes seconds → Discard (old edits and the banner return) → the save lands: `acknowledge` makes the fresh edits `last_saved` and `base_match` Trusted while the screen shows the old edits under the banner. *Close without saving*, or a second Discard (which now restores the fresh edits as Trusted), leaves the discarded answer on disk. `discard_after_an_overlapping_save_restores_what_was_written` covers only the Trusted case.

### IH-4: a late ack after Discard makes the discarded edits `last_saved`; a second Discard brings them back. Reported.

`photo_state.rs` `acknowledge` accepts `ack.revision >= saved_revision`. Edit → snapshot S submitted, still writing → Discard (back to A, revision S+1) → S is acked, `last_saved` = the discarded edits → a second Discard within the autosave wait shows them again. With a doubt (Keep edits, then edit, then Discard before the ack), the ack also makes `base_match` Trusted under the doubt banner. Closely related to IH-3.

### IH-5: Reload while the previous save is still queued, then "Discard them": the discarded edits stay on disk. Reported.

`session.rs` `start_load` (about line 899): with carried edits it passes the carried sidecar and does not consult the queue, so the new opening reads the stale disk; `install` sets `submitted = saved_revision`, so `discard` sees nothing in the queue. Sequence: a photo with no edits file; rotate; the first save (whole-scan hash) is still running; Reload → Fresh with a new lineage, carried edits laid over it → the old save lands (its ack has the old photo id and is ignored) → "Discard them" → the photo returns to the stale fresh state, not dirty. The disk keeps the discarded edits; or, if the user edits again, the new lineage sets the user's own file aside as `.replaced`. Distinct from R4-B1 (`reloaded_carried_edits_should_win_over_an_older_save_beside_the_scan` answers Keep edits).

### IH-6: Cancel after *Close without saving* does not bring back what was thrown away. Code path reported; reachable once the window exists.

`session.rs` (about lines 563–582): `CloseAnyway` drops `carried` and calls `queue.discard_failed()` at once; `CancelClose` only resets `abandoned`. If the close step is `Wait` (another scan's save still running) and the user cancels, the held snapshot of the open photo is gone while the photo still has `submitted == revision`, so the gate says yes, autosave does not resubmit and the save-failed banner has gone. Fix direction: no cancel once `CloseAnyway` has run, or defer the discards to `CloseNow`.

## Low

- **IH-7.** `discard` (about line 817): the held-apart branch runs before the frozen check, so discarding held changes while a Try-again reload carrying a copy of them is loading has no effect: the load lands `Carried` and they reappear under the CarriedOver banner. Not silent. Reported.
- **IH-8.** `a_finished_rebuild_does_not_postpone_the_autosave` (`persistence.rs` about line 1493) pins decision 18 only if the rebuild result arrives within a fixed 300 ms sleep; on a slow host it passes under the old code too. Wait on a checkpoint instead. Reported.
- **IH-9.** `save_queue.rs`: on drop, saves waiting to be retried are abandoned (the writer returns when nothing is *waiting*, even if `retrying` is not empty) and the thread is not joined; decision 14's "finish what is waiting" has no test. A panic in the writer thread (preview, JPEG, sidecar save) leaves `busy` set forever: "Saving…" and a close gate that never opens. Not reachable through today's close path; no panicking input found. Reported.
- **IH-10.** `disk_writer.rs` (about line 195): the first save beside the scan renames unrelated valid edits in the app's folder to `.replaced` (the plan allows it; nothing is deleted), but the `OtherEditsIgnored` notice promised they were left alone and they are never found again by the app. No test opens with `other_ignored` and then saves. Reported.
- **IH-11.** `pe-engine/src/source.rs`: `SourceStamp` derives `PartialEq`, so a modified time or file id the system does not report counts as "the same" (`None == None`); with neither reported, the "same file?" check is length alone. Decision 13 states the opposite rule for `PhotoState`. Reported.
- **IH-12.** `pe-engine/src/scan.rs` (about lines 185 and 233): `load_scan` refuses an undersized memory grant with `TooLarge` before checking the file's stamp, so a scan rewritten larger in place reports "not enough memory" instead of "this file changed while it was being read". Pixels are never wrong. Reported.
- **IH-13.** `pe-color/src/profiles.rs`: a 64-bit FNV-1a hash of the profile bytes is the only identity used for the reduced levels and the renderer's transform cache; a deliberately made collision would reuse the wrong transform. Robustness note. Reported.
- **IH-14.** Sidecar format 2 (`pe-sidecar/src/format.rs`): (a) the `profiles` table and `versions` list are built in full before the 1,000-version limit, so a 16 MiB `edit.json` of `"profiles":["","",…]` can cost a few hundred MB before being refused (estimated; format 1 had the same pattern through `supersedes`); (b) duplicate table entries are accepted (meaning is kept, nothing mis-assigned); (c) the format 1 file in `a_format_1_file_still_loads_and_is_saved_as_format_2` is generated by today's serializer, not a fixed byte-for-byte format 1 file with a custom profile, so a change to how `EditDoc` is written would go unnoticed. Reported. Fix with R5-M3.
- **IH-15.** Tests: the decision 16 path (Discard while a snapshot is on its way) has no test; the 16-bit near-black limits in `precision.rs` are held only by the ignored measurement (the round 5 reviewer ran it by hand and it passed); `quick_preview_is_small_rgba` allows grey preview channels to differ by one step on a wrong premise (the channels are exactly equal); `table_path_keeps_flat_areas` says "a few" steps but allows ±48. Reported.

Noted, no action proposed: `quick_preview` takes the first non-image page, so a reduced infrared page ahead of the thumbnail would be shown (SilverFast marks its infrared page as a mask and puts the thumbnail first); on the Mac only, a main edits file with no read permission plus a folder that refuses new files sends a save to the app's folder where the next open does not look; edits kept only in the app's folder are not found once the scan's bytes change (the plan keys the fallback by fingerprint on purpose).

## Checked and found sound

Colour exactness (dither bounds, rounding, grey to RGB, lcms2 lifetimes and refusals); the memory ledger on every early return; size checks before allocation; untrusted TIFF input; the fingerprint through the same file handle; save-queue ordering, acks once, the save counter never going back; custom profiles shared across undo and versions; the undo size check; format 1 → 2 migration and strict reading of the profile table; decisions 8–10 under format 2; stale and cancelled worker results; the autosave fix (decision 18).
