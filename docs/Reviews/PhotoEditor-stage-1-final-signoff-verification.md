# PhotoEditor — Stage 1 final sign-off verification

**Date:** 14 November 2026  
**Reviewed archive:** PhotoEditor-stage-1-foundation.zip  
**Snapshot:** `7d8c096e6f07f575bba8ecf91af37c0d2dcece62`; cleanup implementation at `d46b173`, tests/dialog at `2af846f`.  
**Archive SHA-256:** `683b8c4a2c39fc8f32d6b0a877fe126ab36755627e65b69793a4c60221184b8d`

## Executive Summary

**Recommendation: ACCEPT STAGE 1 WITH CONDITIONS. Stage 1 readiness: 8/10. R6-B1 is closed. Proceed to Stage 2.**

The remaining demonstrated original-file deletion paths have been removed. Replacement backups are retained; the copy fallback never deletes its source; failed-copy cleanup operates through the file handle it created. The native no-replace installation remains in place. The changed code and permanent tests support closure of both cleanup reproductions.

Independent verification on this Mac completed with **518 tests passed, 0 failed, 5 ignored**. The run includes the original source-rename and commit-window regressions, replacement/rollback tests, three golden comparisons, and the real-sample test against **21 TIFF files**, with whole-file preservation assertions passing.

The conditions are explicit Stage 2 follow-ups and operating limits below. **No further Stage 1 code fix is required by this review.** The score applies to the foundation milestone. The remaining consent, recovery and failure-reporting work prevents a higher readiness score.

**Next useful step:** record this decision against the reviewed snapshot, close R6-B1 in the handover, create the four Stage 2 follow-ups below, and start Stage 2 development. Preserve the new file-ownership rule when extending export.

### Scope and evidence

This is a focused verification of the final cleanup change, building on the previous Stage 1 reviews. The attached brief and response were assessed as project evidence. The source changes since `aee3470` are confined to the export installer, export commit/error handling, Replace dialog, and export tests. Previously closed R5-M3, IH-14, IH-9, R6-M1 and R6-M2 are not reopened.

The project is a local Rust desktop editor for macOS and Windows, with local scan/sidecar storage, background rendering and queued exports. Server/database load assumptions do not apply to this milestone.

| Check | Evidence / result |
|---|---|
| Supplied workspace, unmodified | Independently run on macOS: **518 passed, 0 failed, 5 ignored**, exit 0 |
| Export integration suite | **37 passed**, 1 manual filesystem test ignored |
| Original R6 source-rename and commit-window regressions | Both pass, retained unchanged |
| New retained-backup, copy-source preservation and rollback-conflict guards | All pass |
| Golden renders | All 3 pass; regeneration disabled |
| Real samples | Sample test passes against all 21 local TIFFs; originals' before/after hashes agree |
| Source integrity | Every archived source/document file is byte-for-byte unchanged after tests |
| Windows | Team reports **516 passed, 0 failed, 4 ignored**, plus release golden/sample checks at `170d2ad`; not independently rerun here |
| macOS exFAT disk images | Team reports fresh-name copy success, Replace refusal with old file intact, and disk-full copy preservation; not independently rerun here |

The five independent-run skips are two measurements and three manual filesystem tests. Windows, exFAT-image and release results are attributed to [docs/Reviews/2026-11-14-response-to-round-6-cleanup-check.md](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/docs/Reviews/2026-11-14-response-to-round-6-cleanup-check.md). This review did not repeat live UI responsiveness measurements, cloud-sync tests or physical USB tests. The previously accepted OneDrive deferral remains as recorded at [docs/superpowers/plans/2026-11-12-handover.md:152](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/docs/superpowers/plans/2026-11-12-handover.md:152).

## Blockers / Critical Risks

**No outstanding blocker was confirmed in this focused verification.**

### R6-B1 — CLOSED: export cleanup no longer deletes public replacement paths

**A. Retained replacement backup.** In [crates/pe-engine/src/export.rs:478](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:478), `TempFile::commit` moves the approved destination aside without replacement, checks its identity, installs the new export without replacement, and retains the backup. The former metadata-check-then-`remove_file(aside)` sequence is gone. There is consequently no backup deletion for the previously demonstrated concurrent rename to intercept.

The permanent guard [crates/pe-engine/tests/export.rs:834](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/tests/export.rs:834), `replace_keeps_the_old_file_as_replaced`, passes and verifies both `.replaced` and `.replaced.2` retention.

**B. Copy fallback source and error cleanup.** In [crates/pe-engine/src/install.rs:22](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/install.rs:22), `move_no_replace` never falls back to a copy. Unsupported safe moves return `Unsupported`. Only `put_in_place`, used for the export-owned temporary, can copy into a fresh destination. In [crates/pe-engine/src/install.rs:102](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/install.rs:102), `copy_into_new` uses `create_new`, never unlinks its source, and on failure attempts truncation through its own open destination handle. A different file arriving at the destination pathname cannot redirect that handle to the arriving file.

The permanent `the_copy_never_removes_its_source` guard at [crates/pe-engine/src/install.rs:143](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/install.rs:143) passes. The failed-copy truncation is best-effort: the source is retained even if truncation itself fails. The response's disk-full test demonstrates the expected empty-file result on its tested image.

**C. Unsupported Replace and rollback.** [crates/pe-engine/src/export.rs:492](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:492) maps an unsupported set-aside move to `CantReplaceHere` before modifying the old destination. The error offers a new-name/manual-move workflow at [crates/pe-engine/src/error.rs:25](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/error.rs:25). Rollback uses no-replace restoration; if another file occupies the destination, the displaced file is kept and its path is reported. The deterministic `before_install` test at [crates/pe-engine/tests/export.rs:880](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/tests/export.rs:880) passes with both files intact and `kept_at` populated.

**D. Earlier protection remains intact.** The independent regression at [crates/pe-engine/tests/review_round6_signoff.rs:15](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/tests/review_round6_signoff.rs:15) still preserves an original arriving after the final check. The source-rename regression at [crates/pe-engine/tests/review_round6.rs:16](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/tests/review_round6.rs:16) also passes. Destination-arrival, cancellation and source-alias guards remain green.

The previous two metadata-interception probes are superseded, rather than reported as passing: the intercepted checks/deletions no longer exist. Structural inspection plus the permanent preservation guards test the revised rule without relying on an injection that never fires.

The only pathname deletion in `export.rs`/`install.rs` is [crates/pe-engine/src/export.rs:533](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:533), `TempFile::drop`. Its accepted ownership boundary is the export's own hidden, randomized, `create_new` temporary. Successful native moves mark it committed; successful copies leave only that owned temporary for cleanup. Preserve this boundary in subsequent changes.

## Moderate Improvements

These are recorded follow-ups and accepted operating limits, not additional Stage 1 blockers. Carry them into Stage 2 with the following completion criteria.

| ID / component | Impact and concrete next change | Completion check |
|---|---|---|
| **S2-F1 — Replace confirmation**: [crates/pe-app/src/session.rs:90](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-app/src/session.rs:90), [crates/pe-app/src/export/window.rs:144](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-app/src/export/window.rs:144), [crates/pe-engine/src/export.rs:307](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:307) | The destination stamp is captured when the job starts. A queued export can therefore act on a different file from the one shown at confirmation. Capture the confirmed stamp or explicit “destination absent” state in `ExportRequest` and verify it at execution; request confirmation again on mismatch. Current retained backups mitigate loss, but do not make stale consent correct. | Confirm Replace, change the destination while the job waits, then assert a recoverable refusal and preservation of both files. |
| **S2-F2 — Failed-copy recovery**: [crates/pe-engine/src/install.rs:102](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/install.rs:102), [crates/pe-engine/src/error.rs:21](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/error.rs:21) | Failed fallback copying can leave an empty or partial file; the generic error does not explain it. On affected Mac filesystems, the next Replace is refused. Report the incomplete output path and suggest a fresh name or deliberate manual removal. Retain handle-based cleanup; do not restore public-path deletion. | Disk-full test preserves the source and existing files; the error identifies any leftover output and explains recovery. |
| **S2-F3 — Retained backup storage**: [crates/pe-engine/src/export.rs:400](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:400), [crates/pe-app/src/export/window.rs:144](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-app/src/export/window.rs:144) | Each Replace retains another file; the search stops after 1,000 occupied backup names. Keep this behaviour documented and make exhaustion/recovery clear. Any future cleanup must be a deliberate, reviewed operation with a safe ownership model. | Existing backups are never overwritten; exhaustion produces an actionable explanation. |
| **R6-M1 remainder — Display diagnostics/retry**: [crates/pe-app/src/display_profile.rs:22](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-app/src/display_profile.rs:22), [crates/pe-app/src/worker.rs:1144](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/crates/pe-app/src/worker.rs:1144) | Fallback to sRGB remains silent, and tile errors become `None`. Add a diagnostic and suppress repeated deterministic failures until an input/profile/generation changes. The original invalid-display-profile crash/failure case remains fixed. | Inject a repeatable tile failure; verify bounded retries and a visible diagnostic, then successful retry after a relevant change. |

The handover already records these areas at [docs/superpowers/plans/2026-11-12-handover.md:163](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-cleanup-final/PhotoEditor-stage-1-foundation/docs/superpowers/plans/2026-11-12-handover.md:163). Retained backup files and Mac exFAT/FAT Replace refusal are part of the accepted Stage 1 behaviour and should remain clear to users. Native supported filesystems retain Replace support; fresh-name export remains available through the safe copy fallback where needed.

## What Looks Good

- **The fix removes the destructive operation.** It does not try to close the race with one more metadata check.
- **Installation and public-file movement have separate responsibilities.** Native no-replace movement is preserved, while copying is restricted to installation of the owned temporary.
- **Rollback now has meaningful conflict coverage.** Both files survive and the recovery path reaches the error result.
- **Original-preservation and rendering regressions stay green.** The independent source/commit tests, golden comparisons and 21-sample preservation check all pass.
- **The changed user-facing contract is visible.** Replace explains that the old file is kept, and unsupported Replace provides a practical alternative.
- **Platform evidence and limitations are explicit.** The response distinguishes the disk-image checks and records the deferred work.
