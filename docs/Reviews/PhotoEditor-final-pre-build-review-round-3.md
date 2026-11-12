# PhotoEditor — Final Pre-Build Review, Round 3

**Review date:** 12 November 2026  
**Audience:** Engineering team  
**Scope:** Correctness and edge cases, security, performance, and readiness to begin the stage 1 foundation.

References below use the line numbers in the supplied round 3 copies:

| Reference | Document |
|---|---|
| Foundation plan | `2026-11-11-stage-1-foundation.md` |
| Design | `2026-11-11-photo-editor-design.md` |
| Response | `2026-11-12-response-to-round-2-review.md` |

The response explicitly states that no implementation exists and that the proposed tests have not run (line 31). Findings therefore concern the written contracts. **P1** means required before accepting the affected persistence functionality; **P2** means a moderate improvement.

## Executive Summary

**Build recommendation: conditional GO for the first headless milestone.**

The central architecture is now coherent enough to implement. `Session` owns the application lifecycle, save requests transfer ownership synchronously, queue ordering is independent of document revisions, rebuilds refresh shared derived data without undoing edits, and whole-image allocations have a common ledger. The explicit first milestone and its gate are appropriate.

**Two persistence corrections must be incorporated into that milestone:**

1. Retain the canonical recoverable backup when preserving an old lineage, until the replacement main file has committed.
2. Make the exact written sidecar snapshot available to acknowledgement handling, so `last_saved` can be updated correctly while newer edits exist.

There is also one aggregate-memory issue to address before concurrent TIFF thumbnail work is enabled.

**Production-readiness score: 3/10.** The evidence still consists of documents, without a working application, executed project tests, or laptop benchmarks. The improved build recommendation reflects the stronger design. A higher production-readiness score needs implementation and recorded results.

These corrections are bounded implementation requirements. Proceed with the foundation and its failure tests; the next outside review should examine working milestone code and results.

### Disposition of round 2 findings

“Addressed” here means addressed in the proposed architecture, pending implementation and verification.

| Finding | Round 3 assessment |
|---|---|
| R2-B1 — Save preparation outside the close barrier | Addressed: `submit` takes ownership immediately; preview work runs inside the owned save. |
| R2-B2 — Revision scope across reopenings | Ordering addressed: queue sequence numbers and opening-specific acknowledgement identity have separate roles. The acknowledgement content needs R3-B2 below. |
| R2-B3 — Rebuild rollback and later edits | Addressed: rebuilds share level 0, modify no edit document, and reject obsolete results. |
| R2-B4 — Retained scan allocations | Substantially addressed: shared buffers, allocation reservations, and exports restricted to one opening. See R3-M1 for strip buffers outside the ledger. |
| R2-B5 — Persistence during uncertain scan verification | Addressed: explicit trust state, persistence/export gate, first-save baseline hashing, and one opened source. The heuristic’s remaining limits are stated accurately. |
| R2-M1 — Fallback queue transition | Addressed: one logical request chooses its destination internally and returns one result. |
| R2-M2 — Colour tests | Addressed: full-range measurement on both platforms and assertions for negative and above-one working values. |
| R2-M3 — Export dimension validation | Addressed: one validation gate, checked dimensions, and reservation for the JPEG output buffer. |

The original backup-recovery invariant needs a further correction because the newly added `KeepAside` step introduces the case below.

## Blockers / Critical Risks

### R3-B1. [P1] `KeepAside` can remove the only backup recognized by normal recovery

**Location:** Foundation plan, `save`, lines 915–929; lineage changes at line 1384; recovery tests at lines 957 and 968.

The rule at line 915 requires a valid copy to remain at the main or `.bak` path whenever one existed before saving. The new backup-preservation condition protects a backup only when its lineage equals the lineage being saved.

**Failure sequence:**

1. The main file is damaged; `.bak` is a valid sidecar of lineage X. Normal loading recovers X.
2. The scan has changed and the user chooses *Start again*, producing lineage Y.
3. `KeepAside` copies the damaged main to `.replaced`, then **renames** the valid X backup to `.replaced.bak`, because X differs from Y.
4. `ReplaceMain` fails. The owned temporary file is removed.

The canonical main remains damaged and its `.bak` is gone. `load(path)` can no longer recover the edits it recovered before the attempt. The valid bytes remain in the archive, but automatic recovery requires manual file intervention. This violates the stated invariant.

The focused recovery test at line 968 saves lineage X back over a damaged main. It needs the additional **damaged main + valid backup X + new lineage Y** case.

**Concrete fix:** Copy the abandoned backup into the archive while leaving its canonical `.bak` copy in place until the replacement main has committed. Reuse a verified identical archive on retry. The canonical backup can be replaced by the ordinary backup protocol on a later successful save.

**Required acceptance test:** Recover X from a damaged main, choose *Start again*, and inject failure after backup archival and at `ReplaceMain`. After every failure, ordinary `load(path)` must still recover X without renaming files manually. Repeat with a retry and confirm that archives are not multiplied.

### R3-B2. [P1] Acknowledgements do not identify the complete sidecar that was written

**Location:** Foundation plan, `PhotoState::acknowledge` and `discard_unsaved`, lines 1203–1233; `Saved`/`SaveAck`, lines 1275–1278; acknowledgement behavior at line 1395; tests at lines 1459–1467.

`acknowledge` must update `last_saved`, and `discard_unsaved` must restore that exact saved state. However, the success result contains only the destination, fallback flag, and source-file hash. It does not contain the written documents, version names, metadata, lineage, or save counter.

The working document can change while a write runs. Reconstructing `last_saved` from current state would accidentally include unsaved edits; leaving the old value unchanged would restore an earlier state. A revision number alone cannot reconstruct changes such as renamed versions or export metadata from the `EditDoc` histories.

**This is a contract completion requirement:** the interface is insufficient unless `Session` retains an exact submission-to-snapshot mapping, which is not currently specified.

**Concrete fix:** Return the immutable sidecar actually written in the successful result, including the writer-added baseline fields. Alternatively, retain submitted snapshots by queue sequence until acknowledgement and merge the writer’s final fields into the matching snapshot. Promote only an applicable newer acknowledgement to `last_saved`; preserve newer working edits and their dirty state.

**Required acceptance test:** Block save S1, rename a version and change metadata again to form unsaved S2, then release S1 while holding S2’s debounce. Process the acknowledgement and invoke `DiscardUnsaved`. The complete restored state must equal the sidecar on disk for S1, including version names and metadata. An older acknowledgement must not regress `last_saved` or its saved-location/baseline fields.

## Moderate Improvements

### R3-M1. [P2] The “one LZW strip” allowance is not bounded across concurrent readers

**Location:** Foundation plan, global memory exception at line 33; per-reader strip cache at line 306; decoder buffer ceiling at line 281; aggregate calculation at line 1057; concurrent thumbnails at lines 1558–1559.

The ledger covers persistent image buffers, but excludes the decoded LZW strip. The memory calculation allows one such strip. Each TIFF reader caches its own most recently decoded strip, while two thumbnail jobs may run alongside a scan load.

For single-strip LZW inputs without embedded previews, three readers can therefore retain three large decoded strips. At the expected 120-frame size that can mean roughly 660 MB of strip buffers rather than 220 MB. The permitted per-reader ceiling is higher still. The ledger can remain within budget while these extra allocations exceed the intended process footprint.

**Concrete fix:** Account for decoded-strip buffers in a shared transient-memory budget, or otherwise enforce an aggregate limit across all readers. The reservation must last until the cached strip buffer is released; serializing only the decompression call does not bound buffers retained afterwards.

**Acceptance test:** Run a load and two thumbnail requests against generated large, single-strip LZW TIFFs with no thumbnail pages. Hold each reader after decoding and assert the aggregate reservation/limit. Verify cancellation releases both the buffers and their reservations. Complete this before enabling concurrent TIFF thumbnail work.

## What Looks Good

- **One real lifecycle implementation now serves both app and tests.** `Session` removes the previous risk that the milestone harness would test a second implementation of the application’s decisions. References: Foundation plan, lines 69–102 and 1327–1329.
- **Save ownership and ordering are substantially simpler.** Immediate handoff and queue-assigned sequence numbers address the original preparation and reopening problems. References: lines 1283–1296 and 1391–1398.
- **Rebuild failures no longer require document rollback.** Sharing level 0 and refreshing reduced levels preserves later edits and avoids repeated full-file loads. References: lines 494–496 and 1426–1441.
- **Allocation ownership is explicit.** Reservations travel with pixel buffers, and loads wait for actual release rather than trusting a UI message. References: lines 403–434 and 1051–1056.
- **Scan verification now has a clear persistence gate.** Unconfirmed edits stay in memory, missing baselines require a decision, and the first save owns baseline hashing. References: lines 1364–1405.
- **The revisions preserve useful independent checks.** The TIFF matrix, external-writer fixture, unbounded-colour reference, real-scan checks, and actual-laptop measurements remain appropriate.

### Build and review gate

1. **Start the planned headless foundation.** Implement R3-B1 and R3-B2 directly with their acceptance tests in the sidecar writer and `Session` milestone.
2. **Accept the milestone only after its real-file integration tests pass on Windows and macOS.** Include delayed previews and writes, failed replacements, reopenings, carried edits, fallback saving, baseline verification, and the two new persistence scenarios above. Record the first-save and reopen timings required by the plan.
3. **Review the working milestone and recorded results before beginning the tiled viewer**, as the plan already requires. Add R3-M1 before concurrent TIFF thumbnail work, then verify the full stage 1 memory and performance targets on the 8 GB laptop.

**Validation performed:** document and interface comparison, failure-sequence analysis, and an isolated scratch-file ZIP trace of R3-B1. That trace reproduced the canonical recovery failure and confirmed that retaining the canonical backup avoids it. It used a minimal reader to model the specified routing; it was not a test of `pe-sidecar`. No PhotoEditor code, project test suite, actual heap profile, or laptop benchmark was available to run. The remaining findings must be verified against the implementation.
