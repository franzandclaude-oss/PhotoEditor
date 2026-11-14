# PhotoEditor — R6-B1 closure verification

**Date:** 14 November 2026  
**Archive snapshot:** `aee3470a3d6cad4f93e6ba6fdae8cbdb896b26eb`; implementation at `a2a770f`.  
**Archive SHA-256:** `ef0877e99eb40afefc4c43511eaa6e1f5394b55f0faf6d94089f09d009cf2649`

## Executive Summary

**Stage 1 decision: NOT YET. Acceptance-readiness score remains 7/10.**

The atomic installation change fixes the previously demonstrated destination-overwrite race. The unchanged original regression now passes, and **517 existing tests pass** on this Mac. However, the new replacement/copy protocol still has check-then-delete intervals that can delete the loaded original after a concurrent rename. Two deterministic timing tests demonstrate this. **R6-B1 remains open at P1 for cleanup, rather than initial installation.**

R6-M1 and R6-M2 remain closed with their previously recorded Stage 2 follow-up. R5-M3, IH-14 and IH-9 are not reopened.

**Next useful step:** Billy should remove the destructive cleanup cases, then return the fix with both new timing tests passing. A conservative Stage 1 option is to retain replacement backups and refuse the unsupported-filesystem copy-move fallback until it has a safe protocol. This can preserve the current native no-replace installation and Replace on supported disks.

### Evidence and scope

| Independent Mac check | Result |
|---|---|
| Unmodified supplied workspace suite | **517 passed, 0 failed, 3 ignored** |
| Prior round-6 source and commit-window regressions | Pass; the commit-window test is retained unchanged |
| Real sample test within that run | Passed using the 21 local TIFF samples, including whole-file preservation assertions |
| Three golden comparisons | Passed |
| Two new cleanup interleavings in an isolated test-instrumented copy | **Both fail**; cleanup returns success after the original is deleted |
| Windows and exFAT-image results in the response | Read as team evidence; not independently rerun here |

The unmodified run used locked cached dependencies offline, the optimized development test profile, `PE_SAMPLES` for the real sample folder and disabled golden regeneration. The third ignored test is the manual filesystem-install check.

The new tests require a small **test-only metadata interception patch**, supplied separately. Each calls the real metadata reader, performs one filesystem rename after that read, and returns the metadata snapshot already obtained. The actual comparison, copy, export and deletion code is unchanged. This models a concurrent rename between the metadata read and the subsequent delete, without a sleep or probabilistic scheduler.

The backup test executes the real export path on the Mac's native filesystem. The copy test directly invokes the actual private fallback routine on that same host; it does **not** claim a separate physical USB/exFAT run. This distinction matters: the failing logic is in the fallback's deletion code, irrespective of how the unsupported filesystem selected it.

The supplied archive, original project and real samples were not modified. Only the separate probe copy contains test instrumentation, and its only changes to existing files are the test-only imports/hooks.

## Blockers / Critical Risks

### R6-B1 — P1, remaining cleanup defect: metadata checks do not make deletion conditional

The native no-replace operations are a genuine improvement. The earlier race no longer reaches a replacing rename. The remaining issue is that **checking a pathname and then deleting it are still separate operations**. The pathname can identify the original scan by the time `remove_file` runs.

#### A. Replacement-backup cleanup can delete an original

**Location:** [crates/pe-engine/src/export.rs:492](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-closure/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:492), `TempFile::commit`; specifically the stamp comparison at line 497 followed by `remove_file(aside)` at line 499.

**Reproduction:**

1. Load a generated scan, then move its original aside while keeping the photo open.
2. Export over an existing, unrelated file that is approved for replacement.
3. The protocol moves the approved output to `export.tif.replaced` and installs the new export.
4. Cleanup reads the backup's identity. Immediately afterwards, the original scan is renamed onto that backup pathname.
5. Cleanup uses its earlier matching metadata and deletes `export.tif.replaced`.

**Observed in the real export path:** `Ok(())` is returned, and none of the source/moved/backup/output paths retains the original bytes. The old output was approved for replacement; the original scan was not.

**Regression:** `replacement_cleanup_does_not_delete_an_original_arriving_at_the_backup_name`.

This case uses the native installation path. It cannot be resolved merely by limiting exFAT support.

#### B. Successful copy fallback can delete an original at the public destination

**Location:** [crates/pe-engine/src/install.rs:97](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-closure/PhotoEditor-stage-1-foundation/crates/pe-engine/src/install.rs:97), `copy_into_new`; the successful-copy branch at lines 101–108, particularly `remove_file(from)` at line 103.

**Reproduction:** while the fallback is setting an approved destination aside, it copies that file to its backup. It then reads the metadata at the source pathname before deleting it. If the loaded original arrives at that pathname immediately after the read, `still(from, read)` uses the earlier snapshot and the subsequent delete removes the original.

**Observed:** the real fallback returns `Ok(Moved { ... })`; the approved old export exists in the backup, but the newly arrived original has been unlinked.

**Regression:** `successful_copy_fallback_keeps_an_original_arriving_before_source_unlink`.

The response's stated limit says the remaining delete-after-check happens only after a failed copy. The code and this reproduction show that it also happens **after a successful copy**. The failed-copy cleanup at lines 110–113 has the same pattern and must be considered in the fix.

#### Required fix and acceptance

Do not add another identity check immediately before deletion; that leaves another instance of the same interval.

**A safe conservative Stage 1 approach:**

- Keep the native atomic no-replace installation.
- Retain displaced `.replaced` backups instead of automatically deleting a public, independently replaceable pathname.
- Fail safely when an unsupported filesystem would require copy-then-delete movement of a public filename. Ask for a supported destination/fresh workflow, rather than silently weakening the source-preservation guarantee.

If full fallback and automatic cleanup remain enabled, design them so an intervening pathname change cannot cause deletion of an unrelated file. Avoid deleting a public destination on failed-copy cleanup; preserving a partial file with a clear recovery result is safer than deleting a possible replacement. Any private temporary-file cleanup must have a clearly defined ownership boundary.

**Before sign-off:**

1. Both new tests pass, with the timing interleavings retained or replaced by equivalent permanent hooks.
2. The previous source-identity, destination-arrival, replacement, cancellation and preservation tests remain green.
3. Exercise failed-copy cleanup and the retained-backup/rollback conflict paths.
4. Verify the changed paths on both platforms and any filesystem fallback still enabled. A disabled unsupported fallback should fail before destructive work.

Both failures require a precisely timed concurrent rename; they are not claims of ordinary single-process exports failing randomly. They are demonstrated violations of the original-preservation rule at the filesystem boundary.

## Moderate Improvements

No additional independently confirmed P2 defect is added in this focused check. The response's stated limits receive these dispositions:

| Limit | Review judgement |
|---|---|
| Approval is captured when the export job starts | Keep as an explicit follow-up: queued exports can wait much longer than a fraction of a second. Capture the confirmed destination stamp in the request if the promise is to replace the file the user saw. This does not excuse either source-deletion reproduction. |
| Stranded-file rollback branch lacks a timing test | Add a conflict test when fixing cleanup; assert both files survive and the recovery pathname is reported. The existing no-replace primitive is a sound basis. |
| Concurrent-export test allows sequential success | Reasonable for that scheduling case; the explicit destination-arrival regression is the important no-replace guard. |
| Copy-failure delete-after-check is left open | Cannot be accepted as the only residual cleanup limitation; the successful-copy and native-backup cases above are also present. |
| R6-M1 diagnostics/retry work | Remains Stage 2, as previously accepted. R6-M2 remains closed. |

### Engineer handoff

Because the remaining points are inside private cleanup routines without timing hooks, the handoff contains **two test modules and a small test-only patch**, rather than a new integration-test target.

In an isolated checkout, copy the two modules to their supplied paths and apply `review-only-test-hooks.patch`. The patch switches metadata imports only under `cfg(test)`. Non-test behaviour is unchanged.

~~~sh
cargo test -p pe-engine --lib review_ --locked -- --nocapture --test-threads=1
~~~

Expected on the reviewed snapshot: **2 failed, exit code 101**. The baseline 517-test green result came from the unmodified archive before adding either module. The README gives the exact setup and distinguishes fault injection from ordinary execution.

## What Looks Good

- The previous commit-window regression is unchanged and now passes.
- macOS and Windows use native no-replace moves, with no unconditional replacing rename in the installation step.
- Newly arriving destination files produce a recoverable conflict, and replacement rollback preserves displaced files when restoration conflicts.
- The response records platform evidence and implementation limitations openly.
- Colour/profile and performance-readout fixes remain intact, and existing sample/golden checks stay green.

The next revision should concentrate on the whole cleanup ownership rule. That is the remaining condition for closing R6-B1.
