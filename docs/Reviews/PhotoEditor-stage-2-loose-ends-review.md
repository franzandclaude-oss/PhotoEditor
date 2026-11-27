# PhotoEditor — Stage 2 loose ends review

**Date:** 27 November 2026  
**Snapshot:** archive comment `5e8ec2de11e853d12c99c98969e39996d201ab9a`; the brief identifies implementation `1876293`, with subsequent documentation commits.  
**Archive SHA-256:** `bbbdaeaa40b674a1eb6a0945e643f5aaa25f89f815cf0e91c2b99d5b7ebd85ee`  
**Scope:** changes since the Mac fixes verification at `09fddd9`, including decisions 176–194; closure evidence for the previous conditions. This is a Stage 2 assessment, not a finished-product release score.

## Executive Summary

**Score: 9/10. Decision: ACCEPT WITH CONDITIONS. The previous four acceptance findings can close across the supported platforms on the supplied evidence. One separate P2 finding, S2-L1, should be fixed before merge. Complete the final PC run and the outstanding Drive checks before the merge decision.**

The loose-end work substantially improves file ownership, responsiveness and speed. No new confirmed P0/P1 data-loss, security-breach or crash issue was found in the reviewed changes. The original four regressions remain green. The new export-preset worker path retains a blocking reader, however: a FIFO named `.json` can hold its ordering lock indefinitely. This is separate from the already-fixed settings-preset reader.

Independent Mac validation passes **1,081 workspace tests, 0 failed, 9 ignored**, with all **21 real scans**. An additional release run passes **110 engine tests, 0 failed, 2 ignored**, including the nine golden tests, the real scans and the numerical/reference checks. All five committed golden fixtures remain unchanged; the three accepted Stage 1 fixtures still match byte for byte. A separate review regression fails on the supplied code and passes with the small isolated safe-read change described below.

### Previous conditions: disposition

| Item | Decision and basis |
|---|---|
| **S2-A1 — temporary-file ownership** | **Close for Windows as well as Mac.** The supplied PC step 28 record reports 1,016/0/4, successful retained-handle saves, name clashes and forced copies without sharing/access errors: [docs/superpowers/plans/2026-11-14-stage-2-results.md:479](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/docs/superpowers/plans/2026-11-14-stage-2-results.md:479). This provides the requested Windows evidence; I did not operate that PC independently. |
| **S2-A2 — settings-preset pipe race** | **Closed; no reopening.** Its bounded regression passes, and the safe settings reader remains at [crates/pe-app/src/settings_presets.rs:361](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/settings_presets.rs:361). The new finding concerns export presets in another module. |
| **S2-A3 — Curves precision** | **Close across platforms on the supplied PC results and independent Mac checks.** The exact-input/directional-rounding fix remains intact and its original regression passes. |
| **S2-A4 / Mac C-1 — pending numeric edit ownership** | **Close across platforms on the supplied PC results and independent Mac checks.** The unchanged actual-window cross-check passes. |
| **Ste's PC acceptance** | **Settled on the supplied record**, which says Ste completed and passed the run on 26 November: [docs/Reviews/2026-11-26-response-to-stage-2-acceptance-review.md](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/docs/Reviews/2026-11-26-response-to-stage-2-acceptance-review.md). This is recorded user acceptance, not a new hands-on test by this reviewer. |
| **Stage 1 Tasks 5/6 independent read** | **Already completed; remove the stale open item.** The round 5 brief names both tasks; the review expressly covers colour, scan-loading and memory, and the response verification closes R5-M1/R5-M2. See [docs/Reviews/2026-11-13-round-5-review-brief.md](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/docs/Reviews/2026-11-13-round-5-review-brief.md), [docs/Reviews/PhotoEditor-production-readiness-review-round-5.md:15](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/docs/Reviews/PhotoEditor-production-readiness-review-round-5.md:15) and [docs/Reviews/PhotoEditor-round-5-response-verification.md:50](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/docs/Reviews/PhotoEditor-round-5-response-verification.md:50). I carried an outdated status into the earlier report. No repeat audit is owed for that historical item. |

### Verification and limits

The tests ran on macOS 26.5.1, Apple silicon, from a pinned extraction, with locked offline dependencies, golden regeneration disabled and `PE_SAMPLES` pointing to the existing corpus. The release command selected the engine library, `tone`, `golden` and `samples` targets. The release sample test opened, rendered and exported all 21 TIFFs and verified source preservation. All **298 original archive files** still match after testing. The review changed no production files in the frozen snapshot.

The supplied Windows checks at `17c0022`, `9117d76` and `6f8ae37` are recorded evidence at their stated revisions. They do not replace **PC step 30 on the final code**; its expected 1,065/0/4 is not yet an observed result in this package. Performance measurements and Drive operations below are team records, not independently repeated hardware/cloud tests. The ignored entries include manual/special-disk checks and bounded child helpers, not hidden failures.

## Blockers / Critical Risks

**No new P0/P1 finding.** The reviewed ownership changes do not expose another demonstrated truncation of a scan or edit-loss path. One P2 issue requires a small before-merge repair, below. Full merge sign-off remains conditional on that repair and the final verification evidence.

The sidecar store no longer sweeps old temporary files by filename/age. Its retained-copy failure path empties its own handle and leaves the file: [crates/pe-sidecar/src/store.rs:353](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-sidecar/src/store.rs:353). Its save-local `Temps` cleanup still removes this save's newly created temporaries by pathname, the previously accepted ownership boundary; this is not a claim that all pathname deletion has disappeared.

## Moderate Improvements

### S2-L1 — P2: export-preset loading can block all later preset operations

**Locations:** [crates/pe-app/src/export/presets.rs:86](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/export/presets.rs:86) (`read_preset`), [crates/pe-app/src/export/presets.rs:106](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/export/presets.rs:106) (`load_presets`), and the ordering lock in [crates/pe-app/src/worker.rs:1163](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/worker.rs:1163) / [crates/pe-app/src/worker.rs:1176](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/worker.rs:1176).

**Cause:** export-preset inventory filters the extension, then `read_preset` uses a normal blocking `File::open`. It does not first open without waiting and validate the actual handle as an ordinary file. A FIFO named `Not-a-preset.json` is therefore enough to block; no precisely timed substitution is required. The 64 KB cap only takes effect after the blocking open.

**Impact:** the main window remains responsive after moving this work to the worker, but the preset list never answers. The worker holds `export_preset_io` across the read, so subsequent export-preset lists and saves wait on the same lock; a save can remain at “Saving…”. Those later jobs can also occupy general-job pool threads. The direct reader hang was reproduced; the lock propagation follows the worker code above. No photograph corruption was demonstrated.

**Reproduction:** create a temporary preset directory, create a FIFO named `Not-a-preset.json`, and call the real `load_presets`. The supplied [review_stage2_loose_ends.rs](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/outputs/stage-2-loose-ends-review-handoff/regressions/crates/pe-app/tests/review_stage2_loose_ends.rs) runs that call in a child process, kills it after three seconds if blocked and fails the parent assertion. On the supplied implementation: **1 failed, 1 ignored child helper**. The test uses temporary files only and needs no production hooks.

**Concrete fix:** use the existing nonblocking-open mechanism, then check the opened handle before the bounded read. For example, replacing the initial open with:

```rust
let file = pe_engine::open_without_waiting(path).ok()?;
if !file.metadata().ok()?.is_file() {
    return None;
}
```

This choice retains the export reader's existing link-following behaviour while refusing a pipe or other non-file through the opened handle on Unix. If export presets should refuse links altogether, use the no-follow variant and test that policy explicitly. Preserve the byte cap and the worker's ordering lock; removing that lock is not the repair.

**Verification:** in an isolated copy, the change above makes the bounded regression pass in **0.03 s**, and all **31 existing `exporting` tests pass**. The experiment was restored afterward. The handoff includes the regression, a candidate patch and both logs. The candidate is Mac-tested, not an independently validated Windows production patch.

**Before-merge closure:** apply the safe reader, keep the regression green, retain ordinary/corrupt/oversized-preset behaviour and asynchronous ordering coverage, and run the affected gates on Mac and Windows. Static filtering by pathname alone would leave the substitution race unresolved.

### Numerical accuracy and speed: substantial progress, with one target still short

**Decision 188 is supported within the tested accuracy rule.** [crates/pe-engine/src/tone/colour.rs:278](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-engine/src/tone/colour.rs:278) uses the lookup tables for saturation/vibrance. The independent release run measured worst difference **9.5367e-7** against the exact saturation plan and **5.9605e-7** end to end against `reference_tone`. Both are below **8.6295e-6** (half a 16-bit step plus 1e-6). The saturation test uses a dense 17³ grid, special colours/extended values and 17 sampled settings on each slider; this is strong empirical coverage, not an exhaustive proof over every possible input.

**Decision 194 preserves the shared arithmetic.** [crates/pe-engine/src/tone/stage.rs:348](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-engine/src/tone/stage.rs:348) batches the exact path in blocks; the per-pixel path and block path call the same finishing operations. The block equivalence test passes for partial/exact blocks, channel layouts and special floating-point inputs. The renderer/export continue to use this common stage; separate screen and export tone algorithms have not been introduced. Golden, reference and sample checks pass in release.

The reported laptop benchmark improved **13.6 → 18.6 updates/s**, above 15. The final Mac benchmark reports `Lots.tif` **29.0–29.4 against 30**, and `BAD.tif` **34.8–35.2 against 30**: [docs/superpowers/plans/2026-11-14-stage-2-results.md:618](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/docs/superpowers/plans/2026-11-14-stage-2-results.md:618). Keep the remaining 0.6–1.0 shortfall explicit. The existing acceptance of the performance exception stands; it is not a new blocker. It also does not support claiming that the original 30/s target has been met. For a 10/10 reassessment, meet the remaining target and record a current actual-window result too; the benchmark and the window are different workloads.

The remembered-film work now retries held renames and logs final errors: [crates/pe-app/src/export/folder_memory.rs:66](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/export/folder_memory.rs:66) and [crates/pe-app/src/worker.rs:1046](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/worker.rs:1046). That is useful hardening and diagnostic coverage. The original one-off Windows timeout's cause remains unproven; do not label that root cause fixed merely because later runs pass. No additional blocker is raised against this low-impact remembered-defaults case.

### Next useful step and final merge conditions

1. **Repair S2-L1** and return its passing regression with the normal affected checks.
2. **Complete PC step 30 on the final repair revision:** workspace/project gates, release golden/sample checks, unchanged fixtures and the final speed measurements. See [docs/superpowers/plans/2026-11-14-stage-2-handover.md:227](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/docs/superpowers/plans/2026-11-14-stage-2-handover.md:227). The older PC run cannot certify the newly blocked rendering path.
3. **Finish the Drive acceptance check before merge:** confirm the returned Mac folder shows the PC's Levels gamma **1.50** and preserves the other edits. Also record the incomplete-copy behaviour that the handover expressly says is still untested: [docs/superpowers/plans/2026-11-14-stage-2-handover.md:794](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/docs/superpowers/plans/2026-11-14-stage-2-handover.md:794). A completed PC half alone does not establish the return leg or safe handling of an incomplete transfer.

Those are the remaining implementation/verification conditions for this merge review. There is no requirement to commission another historical Stage 1 Tasks 5/6 audit. Once the evidence is available, the final decision can refer to one pinned revision instead of mixing results from different revisions.

## What Looks Good

- **Sidecar recovery is safer.** Removing the old sweep respects existing files. Retained copies are exclusively created, registered promptly where appropriate, retried through their owned destination handle and emptied on failed fill. The new preservation tests pass.
- **The thumbnail cache no longer grows on every save.** [crates/pe-app/src/strip/thumbs.rs:107](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/strip/thumbs.rs:107) keeps one entry per scan path. Version, validity key, byte/size bounds and checksum turn stale/torn entries into misses; rewriting uses the opened handle. Unix no-follow/nonblocking/link-count checks and Windows reparse checks are explicit. The documented Windows hard-link and parent-directory limits remain limits, not a claim of complete path confinement. The old cache is left untouched; no trimming/deletion subsystem was added.
- **Background result ownership is deliberate.** [crates/pe-app/src/strip/ui.rs:117](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/strip/ui.rs:117) handles stale folder answers and times relisting from completion; [crates/pe-app/src/export/window.rs:349](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-loose-ends-review/crates/pe-app/src/export/window.rs:349) handles preset tokens and older-window saves. The lock from disk work through answer posting prevents older lists from hiding a successful save. The remaining issue is the blocking input read, not that ordering design.
- **The smaller correctness fixes are well targeted.** Rotated sampling maps through source coordinates; a drag returning to its start reuses the original document object; export messages have a defined context. Their regressions pass. The panel annotations and names add no persistent-format changes.
- **The speed changes retain image checks.** Optimization is backed by numerical comparisons and release exports, with the remaining shortfall reported openly rather than hidden by rounding.
