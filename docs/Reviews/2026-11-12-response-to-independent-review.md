# Response to the Production-Readiness Review

**Date:** 12 November 2026
**Responds to:** `PhotoEditor-production-readiness-review.md` (12 November 2026)
**Plain-English version:** `2026-11-12-response-to-independent-review-PLAIN.md`

## Summary

Each of the eleven findings was checked against the text of the plan and the design before anything was changed. All eleven describe real gaps.

| | Count | Findings |
|---|---|---|
| Accepted, fixed as proposed or more strictly | 10 | B1, B2, B3, B4, B5, B6, M2, M3, M4, M5 |
| Accepted, fixed a different way | 1 | M1 |
| Rejected | 0 | |

The one departure is **M1**: the problem is accepted, the suggested remedy (a whole-file hash on every open) is not. The reasoning is in the M1 section below and we would like the reviewer's view on it specifically.

Two findings are accepted with their severity qualified for this product (a single-user desktop app that opens its owner's own scans): B3 and B5. Both are still fixed in full, because the fixes are cheap and the plan's own rules ("never overwrite the original", "no panic from a bad file") require them. The qualification only affects how tight the limits in B5 are.

No code exists yet, so every change is to the plan or the design. Nothing below has been run.

## Revised documents

| Document | What changed |
|---|---|
| `2026-11-11-stage-1-foundation.md` | Global Constraints (3 new rules), Review Focus (items 6–11), Tasks 3, 4, 5, 6, 9, 11, 12, 13a, 13b, 13c, 14, 15, 16, 17, a new "Coverage of the independent review" table, and three new known limits. Each change is marked with its finding number, for example *(B2)*. |
| `2026-11-11-photo-editor-design.md` | Sections 4.3, 4.4, 5.1 and 5.2, each marked "Amended 2026-11-12". None of the 18 user-approved calls changed. |

Line numbers in the review refer to the earlier copies and no longer match; this response refers to tasks and sections.

## Blockers

### B1. Autosave identity and ordering — accepted

**Checked:** `Done::SidecarSaved` carried only a `Result`; saves ran on the shared worker pool; "flushed on window close" had no barrier. Confirmed.

**Change (Task 14):**
- `PhotoState` has `revision` (increments on every change that must reach disk, including undo, redo and version changes) and `saved_revision`. `dirty()` is `revision != saved_revision`; the `dirty` flag is gone.
- A `SaveQueue` with **one dedicated writer thread** is the only writer of sidecars. Requests and acknowledgements carry photo id, path and revision. A waiting request for the same path is replaced by a newer one; an older one is dropped.
- An acknowledgement only ever moves `saved_revision` forward, and only when it is for the open photo and its current path.
- On a photo switch the snapshot is owned by the queue, so the switch does not block and the snapshot cannot be lost. Reopening a scan whose save is still pending waits for it.
- Failed writes are retried, then held (never discarded) and shown to the user.
- Closing is intercepted; the window closes only when the queue is idle, or when the user explicitly chooses to close without saving after a failure.

**Tests:** `saves_for_one_sidecar_run_in_order`, `stale_ack_does_not_clear_newer_edits`, `ack_for_another_photo_or_path_is_ignored`, `switching_photo_keeps_the_pending_save`, `close_waits_for_the_last_save`, `failed_save_is_kept_and_retried`, plus manual checks on a OneDrive folder (Task 17 step 4). These cover the four scenarios the review lists.

### B2. Saving after recovery can destroy the only good backup — accepted

**Checked:** with a corrupt main file and a valid `.bak`, the old step 2 copied the corrupt main over `.bak`; a failure at step 3 then left no good copy. Confirmed. The `ReplaceFileW` point is also accepted: its documented failure modes include one where the replaced file has already been moved.

**Change (Task 12):**
- Stated rule: after a failure at any step, at least one of main and `.bak` still loads and validates, if one did before.
- The backup step runs **only if the current main file loads and validates at save time**. This is stricter than tracking which copy was validated at load: it also covers a main file that was damaged after it was loaded.
- `ReplaceFileW` is removed. Both replacements are plain replacing renames, which either replace or leave the destination as it was.
- The state after a failure at each of the four steps is written out in the plan.

**Tests:** `save_after_recovery_keeps_the_good_backup`, and `fault_at_every_step_never_loses_the_last_good_copy`, which injects a failure at every step from three starting states (no sidecar; valid main and backup; corrupt main with valid backup).

### B3. Fixed temporary filenames — accepted

**Checked:** export used `<dest>.part`; sidecar save used `<path>.tmp` and `<path>.bak.tmp`. Confirmed.

**Severity note:** two simultaneous exports to one destination are unlikely with one user, and the app now runs one export at a time. The fix is made anyway.

**Change (Global Constraints; Tasks 11, 12, 16):**
- Every temporary file has a unique name, is created with `create_new(true)`, and is deleted only by the operation that created it. Pre-existing `.part` and `.tmp` files are never touched.
- Replacement behaviour is defined: an existing export is replaced by the final rename and stays intact until then; the dialog asks first.
- The app runs one export at a time, and one sidecar write at a time (B1).
- **Check/open race:** pixels are only ever written into the freshly created temporary file, so nothing is written *through* the destination path. The remaining risk is the final rename replacing the scan's own directory entry. It is closed by (1) the file-identity check before starting, (2) the same check again immediately before the rename, and (3) on Windows, holding the scan open without delete sharing for the length of the export, so the OS refuses the rename.

**Residual, stated in the plan's known limits:** macOS has no equivalent of (3), so a sub-millisecond window remains between check (2) and the rename. We judge that acceptable for this product. **We would welcome the reviewer's view on whether it is.**

**Tests:** `concurrent_exports_to_one_destination`, `cancel_removes_only_its_own_temp`, `failed_export_keeps_the_existing_destination`, `scan_swapped_in_before_rename_is_refused`, `foreign_tmp_files_are_left_alone`.

### B4. Changing the input profile can discard the change — accepted

**Checked:** the profile change went back through the open sequence, which reads the sidecar; autosave is debounced by 500 ms and no sidecar exists before the first save. Confirmed. This would have been hit in normal use.

**Change (Task 6, Task 14):**
- The open sequence runs once per photo. `PhotoState::open` is the only place a sidecar is read into an open photo.
- A new `Job::Rebuild` re-runs only the profile-dependent steps, from an immutable snapshot of the in-memory document. It never reads the sidecar or touches `PhotoState`.
- The result is accepted only if the photo is still open and the document's rebuild key (input profile choice and scan type) still equals the one the rebuild was made for. Histories, revisions, dirty state and the selected version are untouched.
- A failed rebuild undoes the edit that asked for it.

**One deliberate difference from the suggested fix:** the review says to accept the result only if the document *revision* is still current. We compare the rebuild key instead. A rotation made while the rebuild runs changes the revision but not the pixels the rebuild produces, so discarding the result would waste the work for no benefit. Any change to the key itself triggers a new rebuild and the old result is dropped.

**Tests:** `profile_change_before_first_autosave_is_kept`, `rebuild_for_a_superseded_profile_is_dropped`, `changes_that_need_a_rebuild` (covers switching between versions with different profiles), `failed_rebuild_undoes_the_change`.

### B5. Input limits do not prevent memory exhaustion — accepted

**Checked:** the plan set the TIFF crate's `Limits` only; raster allocation followed declared dimensions; the sidecar was deserialised with no semantic checks. Confirmed.

**Severity note:** the files are the owner's own scans, not hostile input, so the limits are set generously (well above anything the scanner can produce) to refuse nonsense rather than to ration normal use. They are still enforced before allocation.

**Change (Global Constraints; Tasks 3, 6, 12, 15):**
- TIFF, at `open`, with checked arithmetic: page-chain length and loop detection; maximum side and pixel count; strip count; every strip within the file; uncompressed strip sizes; and a ceiling on LZW expansion (4,096×, above what 12-bit LZW can achieve), so a tiny file cannot claim a large decoded size.
- Memory: `scan_bytes_needed` (image, reduced levels, IR page) is checked against `scan_budget` (a quarter of RAM) before anything is allocated; buffers sized from file contents use `try_reserve_exact`.
- Sidecar: entry-count limit; `edit.json` and `preview.jpg` size limits enforced on the declared size and again while reading; `Sidecar::validate` (non-empty versions, valid `current`, valid geometry, bounded names, valid custom profile) runs inside `load`, so an invalid sidecar is treated as corrupt and the backup is tried.
- Preview and cached thumbnail JPEGs: header dimensions and byte size are checked before decoding.
- The custom uncompressed-strip path and the LZW path are both bounded by the same validation.

**Tests:** `huge_claim_in_a_tiny_file_is_refused`, `page_chain_is_bounded`, `oversized_tag_is_refused`, `damaged_strip_is_an_error_not_a_panic`, `scan_bytes_needed_values`, `oversized_scan_is_refused_before_allocation`, `oversized_sidecar_entries_are_refused`, `invalid_contents_are_refused`, `oversized_preview_is_not_decoded`.

**Consequence to note:** because strip extents are now checked at `open`, a truncated file is reported at `open` rather than at the first read. The existing truncation test was updated to match.

### B6. Stale work is discarded but not bounded — accepted

**Checked:** each queued tile job held an `Arc<Renderer>` and so the scan; stale results were dropped only after rendering; the 8-uploads-per-frame limit did not bound finished tiles in memory. Confirmed.

**Change (Global Constraints; Tasks 9, 13a, 13b, 15, 16):**
- Tiles are no longer queued. The worker holds one **wanted list**, replaced every frame, so there is no backlog to go stale. Duplicate requests do not start twice.
- A cap of 32 tiles in flight counts tiles being rendered **and** finished tiles not yet taken by the UI (about 34 MB).
- A tile re-checks its photo and generation when it starts, and is skipped without rendering if stale.
- The wanted list holds the renderer **weakly**, so wanting a tile never keeps a scan alive.
- One load at a time; a new load starts only after a cancelled one has released its buffers.
- Before a load allocates, the bytes of scans already alive are added to its requirement and checked against the budget; if they do not fit, the open photo is released first.
- `TileCache::set_scan` stops late work for a previous photo refilling the cache.
- Thumbnails use the same wanted-list rule; exports run one at a time and cannot queue across photos.
- The worst-case memory total is written out in Task 13a and measured in Task 17.

**Tests:** `stale_tile_requests_are_skipped_not_rendered`, `duplicate_wants_run_once`, `in_flight_cap_holds`, `dropping_a_photo_frees_its_scan`, `second_load_waits_for_the_first_to_stop`, `oversized_pair_releases_current_first`, `cache_keeps_only_the_named_scan`, and the rapid-switching measurement in Task 17 step 4 (peak memory, settled memory, latency to a sharp view, with and without an export running).

## Moderate improvements

### M1. Sampled fingerprint — problem accepted, different fix

**Checked:** the fingerprint hashed the first and last 1 MiB only. A change in the middle of a file of unchanged length was invisible. Confirmed.

**The suggested fix** was to use the sampled fingerprint for lookup and then verify a whole-file digest before attaching edits.

**Why we have not done exactly that:**

1. **Cost on every open.** The open targets on the 8 GB laptop are 2 s for a 35mm scan and 6 s for a ~300 MB medium-format raw scan. A whole-file digest means reading the file twice on the open path (once to hash, once to decode; an LZW file cannot be hashed and decoded in one pass through the decoder). That is a large share of the budget, paid on every open of every photo, to guard against an event that is rare.
2. **What the event actually is.** The realistic case is a scan re-made under the same name. For that to pass a sampled hash, the sampled regions of two separate scans would have to be byte-identical. Film grain and scanner noise rule that out for uncompressed data wherever the samples fall on pixels; for LZW data a re-scan changes the length. The case sampling genuinely cannot see is a *small in-place edit in the middle of the file at unchanged length*, made by another program.

**What we have done instead (Task 6 "Fingerprint", Task 12, Task 14):**

- **Sample the whole file, not just its ends.** First 1 MiB, last 1 MiB, and 32 blocks of 64 KiB spread evenly between: about 4 MiB and 34 seeks, a few milliseconds.
- **Store the modified time and a whole-file hash in the sidecar.** The whole-file hash is computed once per scan, in the background, off the open path.
- **Use the whole-file hash exactly when there is a reason to doubt.** On open: fingerprint equal and modified time equal → accept at once. Fingerprint equal but modified time different or missing → open as normal, compute the whole-file hash in the background, compare with the stored one, and raise the existing "This scan has changed" banner on a mismatch.
- **One snapshot.** The file's length and modified time are recorded when it is fingerprinted and compared again after the last row is decoded; a difference is reported as "changed while opening". This addresses the review's point that metadata, hashing and decoding must refer to the same file state.
- **Cached pixels.** The tile cache is in memory only and keyed to the open scan; the thumbnail cache is keyed by length and modified time. Neither can outlive a changed file on the strength of the sampled hash.

**What this gives up, stated plainly.** The suggested fix catches every change. Ours misses exactly one case: a change that keeps the file's length, falls entirely between the 34 sampled regions, **and** leaves the modified time untouched. That requires a tool that deliberately restores timestamps. In that case edits made for the old pixels would be shown on the new ones without a warning. The original scan is still never modified, and the edits are still non-destructive and removable.

**What it buys.** No added cost on the open path in the normal case, and the full guarantee of the suggested fix in every case where the modified time gives any hint of a change.

**If the reviewer still prefers verification on every open,** the lowest-cost way to add it later is to hash in the background on every open rather than only when the modified time differs; the structure above already supports that with a one-line policy change. We would want to see it measured on the laptop first.

**Tests:** `fingerprint_samples_the_middle` (which also asserts the gap case is *not* detected by the sample and *is* detected by the whole-file hash, so the limit is documented in code), `full_hash_is_stable_and_cancellable`, `file_changed_during_load_is_reported`, `scan_verification_rules`, `old_sidecar_without_scan_stamp_loads`.

### M2. Tile seams under linear filtering — accepted

**Checked:** each tile texture held only its own pixels; rectangles were snapped per tile. Snapping fixes gaps, not filtering. Confirmed.

**Change (Tasks 9, 13a, 13b; design 4.3):**
- Every display tile carries a one-pixel border of real neighbouring pixels, rendered through the same pipeline with the same position-based dither, so a border pixel is byte-identical to that pixel in the neighbouring tile. Texture coordinates address the inner area only.
- Below 100% (linear filtering) tile rectangles are no longer snapped individually: neighbouring tiles share bit-identical edge coordinates and the screen-to-image mapping is one affine function across all tiles. At 100% and above (nearest filtering) rectangles are still snapped.

**Tests:** `gutter_holds_the_neighbours_pixels`; `tiled_sampling_equals_continuous_sampling`, which compares a CPU model of bilinear sampling over tiled textures with the same sampling over one continuous image, at fractional scales, across boundaries and in partial edge tiles, and also asserts that the comparison **fails** with the border removed.

### M3. Colour tolerance exempts more than near-black channels — accepted

**Checked:** `export_tiff16_matches_source` allowed ±64 on all three channels of a pixel whenever any one channel was below 514; the ±64 figure was an estimate; `wide_gamut_survives_working_space` used Adobe RGB red, which lies inside ProPhoto and so cannot show clipping. Confirmed on all three points.

**Change (Tasks 5, 11):**
- Tolerance is applied **per channel**: a bright channel must be within ±1 whatever its neighbours are.
- The near-black bound and threshold are now **measured** (Task 5 step 5) with the committed profiles and real transform settings, recorded, and used as named constants. If the measurement exceeds the estimate, work stops and it is reported; the tolerance is not widened.
- Every channel must additionally be within 4e-5 of the source in linear light.
- New test `working_space_keeps_out_of_range_values` uses a profile with primaries outside ProPhoto and asserts a genuinely negative working value survives. The Adobe RGB test stays but no longer claims to prove non-clipping.
- Values above 1 cannot come from an ICC conversion; they first arise in resampling, so `resizer_keeps_overshoot` covers them there.

### M4. Display-profile discovery does file I/O on the frame loop — accepted

**Checked:** `display_profile(frame)` was synchronous, read the profile file on Windows, parsed it, and was called once a second from the UI. That contradicts the plan's own rule. Confirmed.

**Change (Task 13c):**
- The UI thread only asks which monitor the window is on (an in-memory OS query) and consults a cached state object that never blocks.
- Reading the profile file and parsing the profile happen on the worker; a result is applied only if it is for the current monitor and its profile actually differs.
- macOS note: AppKit must be called on the main thread, and `NSScreen.colorSpace.ICCProfileData` is an in-memory copy, not a file read. Those bytes are fetched on the main thread only when a check is due and are parsed on the worker.

**Tests:** `display_profile_is_polled_off_thread_once_a_second`, `monitor_change_is_read_at_once`, `result_for_a_monitor_we_left_is_ignored`, `changed_profile_reports_true`.

### M5. Heal invalidation must include source dependencies — accepted

**Checked:** design 5.2 said editing an early heal re-bakes "only the later heals that overlap it". A later clone that reads from the edited area and writes elsewhere would be left stale. Confirmed.

**Change (design 5.2):** each heal records its read footprint (source patch, blending neighbourhood, grain samples); editing a heal re-bakes every later heal whose read footprint touches the changed pixels, transitively. This is stage 4 work; the stage 4 plan will pin it with tests.

## What we would like the second look to focus on

1. **M1:** is the hybrid (wider sampling, modified time, whole-file hash only on doubt) an acceptable answer, given the stated residual?
2. **B3:** is the remaining sub-millisecond window on macOS acceptable for this product?
3. **B4:** accepting a rebuild by its key rather than by document revision.
4. **B1:** the photo-switch path, where the save is owned by the queue and the switch does not wait.
5. Anything the first-round fixes have themselves introduced.
