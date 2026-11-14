# PhotoEditor — Production-Readiness Review, Round 2

**Review date:** 12 November 2026  
**Audience:** Engineering team  
**Scope:** Correctness and edge cases, security, and performance  
**Assessment basis:** Revised design, revised stage 1 implementation plan, the engineering response, and the first independent review.

Source references use these filenames and the line numbers in the supplied round 2 copies:

| Reference | Document |
|---|---|
| Foundation plan | `2026-11-11-stage-1-foundation.md` |
| Design | `2026-11-11-photo-editor-design.md` |
| Response | `2026-11-12-response-to-independent-review.md` |
| First review | `PhotoEditor-production-readiness-review.md` |

Component names refer to proposed interfaces. No source code or executed project tests were supplied; the response explicitly confirms this at line 21. **P1** means a high-priority issue to resolve before production use; **P2** means a moderate improvement.

## Executive Summary

**Production-readiness score: 3/10 — unchanged because this remains an unimplemented design with unresolved persistence and memory risks.**

The revisions substantially improve the design. The original backup-recovery failure sequence is addressed, temporary files are exclusively created and owned, tile filtering now has neighboring-pixel borders, input validation is much more explicit, and display-profile parsing has moved off the UI thread. These improvements should be retained.

The main remaining problems occur between the newly specified components. Save preparation is outside the close barrier; queue ordering does not define revision scope across reopening; rebuild failure handling can interfere with later edits; queued exports can retain more scans than the memory calculation allows; and asynchronous scan verification can allow the existing edits file to be overwritten before the user resolves a mismatch.

### Recommended next step

Clarify the remaining save, rebuild, verification, and memory-ownership rules in a focused revision, then implement a small end-to-end foundation: **open → edit → save → close → reopen**. Make the relevant findings below executable acceptance tests as that path is built.

Start with save preparation and persistence: deliberately block the preview worker, delay writes, fail a write, and reopen the same photo under a new photo lifetime. Confirm that edits remain owned until saved, closing waits for all required work, and reopening loads the latest acknowledged state. Extend the same foundation with failed profile rebuilds, delayed scan verification, fallback saving, and queued exports across rebuilds; verify that later edits survive and memory admission counts every retained image.

The next review should assess the working implementation and recorded test results. Complete the remaining P1 acceptance tests before treating the foundation as production-ready.

### Disposition of the first review

“Addressed” below means addressed in the proposed design, subject to implementation and verification.

| First-review finding | Round 2 assessment |
|---|---|
| B1 — Autosave identity and ordering | Partially addressed. Dedicated writer and acknowledgements are sound; see R2-B1, R2-B2, and R2-M1. |
| B2 — Backup recovery | Original failure sequence addressed by validating the main copy before promoting it to backup. |
| B3 — Temporary files | Core issue addressed. Accept the exclusive-temp approach; correct the macOS race explanation discussed below. |
| B4 — Profile reload discards edits | Successful rebuild path addressed. Failure handling remains incomplete; see R2-B3. |
| B5 — Malformed input limits | Substantially addressed in the design. Verify that checks precede allocations in the actual decoder integration. |
| B6 — Unbounded background work | Tile backlog addressed; scan ownership and admission remain incomplete; see R2-B4. |
| M1 — Fingerprints | Wider sampling is useful, but the hybrid policy needs the safeguards in R2-B5. |
| M2 — Tile seams | Addressed by gutters, shared affine mapping, and a test that must fail without gutters. |
| M3 — Colour tolerances | Per-channel tolerances addressed; measurement and above-one coverage still need correction; see R2-M2. |
| M4 — Display-profile I/O | Addressed in the proposed UI/worker split. |
| M5 — Heal dependencies | Addressed at the architectural level; stage 4 tests remain appropriately deferred. |

**Decisions on the alternatives raised in the response:**

- **Rebuild acceptance by dependency key:** approved, provided the key covers the source snapshot and all rebuild inputs. An unrelated rotation should not invalidate a usable pyramid. Failure handling needs separate request identity and rollback rules.
- **Photo switching without waiting for disk:** approved once the save is registered as pending before asynchronous preview preparation and remains owned through completion.
- **Hybrid fingerprint policy:** acceptable as an explicitly limited fast-open policy for this product after R2-B5 is fixed. It cannot provide the full guarantee claimed in the response.
- **macOS export residual:** the core temporary-file fix is acceptable for ordinary single-user use. A final-component symlink or hard-link swap is not the stated original-overwrite mechanism: replacing that alias leaves the scan’s original directory entry and bytes intact. Namespace changes involving source names or parent directories are a different case. Remove the unmeasured “well under a millisecond” guarantee and state the supported assumptions. See Foundation plan, lines 679–684, and the evidence under What Looks Good.

## Blockers / Critical Risks

### R2-B1. [P1] The close and reopen barriers exclude saves still preparing their preview

**Location:** `SaveQueue::is_pending`, `SaveQueue::is_idle`, and autosave preparation; Foundation plan, lines 1027–1030 and 1051–1056.

The snapshot is captured on the UI thread, but it is not enqueued until the worker has rendered its preview. Meanwhile, `is_idle()` only counts queued, writing, and failed requests. The close path checks this narrower state.

**Failure sequence:** edit a photo; request close while the queue is otherwise idle; block the preview worker. The final document exists only in a preparation job, but `is_idle()` can already permit closing. The proposed close test bypasses this stage by giving the queue a ready request. The same gap affects a quick return to a photo before its prepared request is enqueued.

**Concrete fix:** Register the owned document snapshot and a pending save ticket synchronously, before starting optional preview work. The close and reopen barriers must include preparation, writing, retries, and final acknowledgement. A preview must never delay the ownership transfer; omit it when necessary.

**Verification:** Block preview preparation, request close, and assert that closing is refused. Switch A → B → A while A’s preview is blocked and confirm that A cannot reopen stale disk state. Also test preview failure and cancellation.

### R2-B2. [P1] Save ordering compares revisions whose scope ends when a photo is closed

**Location:** `PhotoState::revision`, `SaveQueue::enqueue`, and ordering test; Foundation plan, lines 989–990, 1020–1025, and 1068.

The revision is defined as never reset **while the photo is open**. Queue coalescing and rejection are defined by destination path and numeric revision, and the test requires an older revision submitted after a completed newer write to be dropped. No reset or epoch rule is defined when the same path is reopened with a new `PhotoId`.

**Failure sequence permitted by the contract:** save revision 10 for A; close A; reopen A with a new photo lifetime and a revision counter starting at 0; edit once. A path-level high-water mark of 10 can reject the new revision 1 as stale. Merely attaching `PhotoId` to acknowledgements does not fix queue comparison.

**Concrete fix:** Define separate ordering and acknowledgement identities. Use a queue-assigned monotonic sequence or an explicitly ordered photo epoch plus document revision. Compare document revisions only within their declared epoch. Specify when completed path state is retired and how late preparation results from an old epoch are rejected.

**Verification:** Save a high revision, switch away, reopen the same path, and successfully persist its first new edit. Then deliver a delayed preparation result from the previous opening and prove it cannot overwrite the new state.

### R2-B3. [P1] Failed rebuilds do not define a safe rollback when later edits exist

**Location:** `Job::Rebuild`, completion handling, and rebuild tests; Foundation plan, lines 1045–1048 and 1074–1077.

The successful-result key check is appropriate. The failure instruction—“undoes the edit that asked for it”—does not define how to handle later edits, a different selected version, or an obsolete failed request. The available history API supplies ordinary undo, not selective rollback.

**Failure sequence:** select a new profile, rotate while its rebuild runs, then let the rebuild fail. Ordinary undo removes the rotation and leaves the failed profile selected. Restoring the entire old document instead loses the rotation. A failed request from a superseded profile must not undo the replacement choice or affect another version.

The submission rule also compares the current key only with the displayed renderer’s key. Until rebuilding finishes, an unrelated rotation still sees a mismatch and can cancel and restart the same rebuild unnecessarily.

**Concrete fix:** Track the requested rebuild key separately from the displayed key and avoid restarting identical work. Ignore obsolete failures using request identity. Either stage the profile change until rebuilding succeeds, or define a rollback that preserves subsequent independent edits and the correct version. Do not implement this as an unconditional history undo.

**Verification:** Fail a rebuild after a rotation; after switching versions; and after a newer profile request succeeds. Later edits and the selected version must survive. Repeated rotations must not restart a rebuild with the same inputs.

### R2-B4. [P1] Queued exports can retain more scans than the memory model counts

**Location:** Export job ownership and queue rules; Foundation plan, lines 1162, 1166, and 1174. Load admission and memory calculation: lines 868–869. Rebuild allocation: line 1045.

`Job::Export` owns a renderer and scan snapshot. Up to eight exports of the same photo may wait behind a running export. A profile rebuild creates a new scan allocation, but the queue rule compares photo identity rather than the scan allocation it retains.

**Failure sequence:** block one export; rebuild the same photo under another profile; queue an export; repeat. The queued requests can each retain a different full scan even though all belong to the same `PhotoId`. The admission rule counts the running export and open photo, not every queued snapshot.

For the specified 5400 × 6800 RGB16 + IR fixture, one retained scan and its pyramid require about 366.9 MB. Nine distinct snapshots retain about **3.08 GiB before tile caches, textures, decoder buffers, or UI memory**. This exceeds both the asserted scan budget and the intended laptop footprint.

`ReleaseCurrent` also needs an acknowledgement or equivalent ownership barrier: sending the UI a release message does not itself prove that the old scan and other references have been freed before allocation begins.

**Concrete fix:** Admit work using a shared memory reservation system that accounts for every distinct live scan, including queued exports, rebuilds, and in-flight rendering. Alternatively, reject or defer exports requiring additional retained scan generations. Wait for confirmed release before relying on reclaimed memory. The queue length alone is not a memory bound.

**Verification:** Block export completion, queue exports across successive profile rebuilds, and count live scan allocations. Test that admission refuses work before exceeding the budget. Delay the UI’s handling of `ReleaseCurrent` and confirm that allocation waits.

### R2-B5. [P1] Background verification can overwrite the edits being checked before a mismatch is resolved

**Location:** Fingerprint policy and background verification; Foundation plan, lines 392–402, 1055–1058; Response, lines 139–149.

When the sampled fingerprint matches but the modified time differs, the photo opens with the existing edits and whole-file verification happens later. No provisional/read-only persistence state is specified. Ordinary autosave can therefore replace the main sidecar and rotate its backup before the hash reports `Changed`. After multiple saves, the untouched pre-verification sidecar may no longer be retained by either file.

A second gap exists when no baseline whole-file hash was saved. The code treats `FirstHash` as a match. If the initial background hash was cancelled when the photo closed, a later unsampled modification with an ordinary changed timestamp can become the first accepted baseline. This is outside the stated residual of “unchanged modified time.”

The “one snapshot” claim is also stronger than its mechanism: metadata is read before `file_stamp`, subsequent functions reopen by path, and comparing length plus millisecond modification time does not prove that all reads saw one file generation. Equal timestamps do not require deliberate timestamp restoration; FAT write timestamps, for example, have two-second resolution. See [Microsoft’s file-time documentation](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfiletime).

**Concrete fix:** Keep verification state explicit. On an uncertain match, preserve the existing sidecar and prevent automatic replacement or export using its edits until verification succeeds or the user chooses the existing *Keep edits* action. A missing baseline must remain unverified rather than be presented as a verified match. Bind metadata, decoding, and hashing to an opened source identity and record the stamp belonging to the hash; reject changes detected during hashing. Describe sampling plus timestamps as a heuristic with explicit residuals.

**Verification:** Delay a known-hash mismatch through multiple edit/debounce cycles and confirm the previous sidecar is preserved. Cancel the initial hash, modify an unsampled region with a changed timestamp, and reopen. Also replace the source between metadata reading and decoding, and modify it while hashing.

## Moderate Improvements

### R2-M1. [P2] Saving to the fallback folder needs a complete queue state transition

**Location:** Fallback re-enqueue and acknowledgement rules; Foundation plan, lines 1027–1033, 1053–1056, and 1070.

An unwritable original path leaves a retained failed request. The plan then enqueues the snapshot under the fallback path, but does not remove or migrate the original failure, update the active destination, or associate both paths with one logical save. The acknowledgement test explicitly ignores acknowledgements for a different path.

A successful fallback save can consequently leave the photo dirty, the original path permanently pending, and closing or reopening blocked despite the edits having reached the fallback file.

**Concrete fix:** Treat fallback as migration of one logical save request. Track the requested and actual destinations, retire the original failed slot when migration succeeds, update destination routing, and acknowledge the revision against its actual saved location.

**Verification:** Force the scan folder to be read-only, save successfully to fallback, then close and reopen. The queue must become idle, the document must be clean, and the fallback edits must load.

### R2-M2. [P2] Colour tests still leave gaps in the claimed precision and unbounded behavior

**Location:** Foundation plan, lines 327, 340, and 692; Response, lines 168–172.

Applying near-black tolerance per channel is the correct repair. However, the measurement sweeps only input values 0–1023 while promising to report if errors extend above 1023. That experiment cannot establish where errors cease across the rest of the range.

The statement that ICC conversion cannot produce values above one is also incorrect for the proposed unbounded conversion between different RGB primaries. An analytic Bradford-adapted AP0-green → linear ProPhoto calculation gives approximately `[-0.16857, 1.08315, 0.00998]`: both a negative component and an above-one component. The LittleCMS maintainer likewise describes floating-point transforms as supporting unbounded values. See [maintainer explanation](https://sourceforge.net/p/lcms/mailman/message/37883191/).

**Concrete fix:** Sweep the full 16-bit channel range under the documented surrounding-channel cases, measure on both platforms, and commit the resulting thresholds. Extend the AP0 fixture to assert that both negative and above-one working values survive. Keep the Lanczos overshoot test as a separate resizer check.

### R2-M3. [P2] Export dimensions need their own validation and memory admission

**Location:** `ExportSize`, `output_pixels`, `Resizer::new`, JPEG buffering, and preset loading; Foundation plan, lines 623, 657–675, 1149, and 1161.

The new file-input limits do not define limits for requested export dimensions. `LongEdgePx(0)`, zero or negative print inputs, a rounded zero short side, and extremely large sizes can still reach an infallible dimension calculation or resizer interface. User presets are another entry point for these values. JPEG export allocates the entire output RGB buffer, so a large requested size can defeat the memory limits even when the input scan is small.

**Concrete fix:** Validate a resolved export specification before starting work. Require finite positive print values, nonzero output dimensions, checked pixel/byte arithmetic, encoder-compatible dimensions, and an output-memory reservation. Return a recoverable validation error instead of allowing invalid sizes into the resizer or encoder.

**Verification:** Zero, negative and non-finite print values; extreme aspect ratios; maximum integer dimensions; malformed presets; and a small scan requested as an oversized JPEG. These must be rejected before allocating the output buffer or replacing a destination.

## What Looks Good

- **The response engages with the actual failure sequences.** It supplies concrete contracts and targeted tests rather than merely marking the original findings accepted.
- **Backup recovery is materially repaired.** Skipping backup promotion when the main copy is invalid addresses the original loss of the only good copy. Implement a main-only validation helper; do not accidentally use fallback-loading success as evidence that the main file itself is valid. Reference: Foundation plan, lines 757–788.
- **Exclusive temporary files resolve the original truncation and cleanup collision.** In isolated tests on this Mac, renaming an export over a final-component symlink and over a separate hard link left the scan bytes unchanged in both cases. This validates the narrower rename behavior, not a complete defense against arbitrary parent-directory or source-name changes. See [Apple’s rename documentation](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/rename.2.html).
- **The bounded tile wanted-list design is a substantial improvement.** Weak renderer references, an in-flight count that includes completed tiles, and stale checks before rendering address the previous backlog problem. References: Foundation plan, lines 834–866.
- **The tile seam test has a useful negative control.** Requiring the comparison to fail when gutters are removed demonstrates that the proposed test can detect the defect it is meant to prevent. Reference: Foundation plan, line 878.
- **The display-profile worker split and transitive heal read footprints are appropriate.** Both address their original correctness/performance concerns without unnecessary architectural expansion. References: Foundation plan, lines 938–961; Design, line 161.

**Validation performed for this review:** comparison of the response with the revised plan and design; authoritative filesystem and CMS documentation checks; isolated macOS rename probes using scratch files; an analytic RGB colour-space conversion; and retained-memory calculations from the specified dimensions and queue ownership. No PhotoEditor build, project test suite, actual heap profile, crash-durability test, or laptop benchmark was run because the implementation was not supplied. The isolated probes and calculations do not constitute tests of PhotoEditor.
