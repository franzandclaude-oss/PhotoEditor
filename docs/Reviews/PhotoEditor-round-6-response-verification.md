# PhotoEditor — round 6 focused sign-off verification

**Date:** 14 November 2026  
**Snapshot:** `87fffb73d1981190597c4f8dfcd22c5a04aca401`; code as at `d364d81`.  
**Archive SHA-256:** `7b14e008ea4e339f9695c9c82cc0ca42a222b72a7496f0a6bcb48c13fa73da16`

## Executive Summary

**Stage 1 decision: NOT YET. Acceptance-readiness score remains 7/10.**

The original three round-6 reproductions now pass unchanged. The moved-source identity checks fix the originally reported sequence; the screen-profile and longest-gap defects are fixed. However, a deterministic test of the acknowledged interval between the final identity check and the destination rename still destroys the original scan. **R6-B1 is partially fixed and remains open at P1.**

This is a focused verification of the supplied response and changes since `c359791`. It does not reopen R5-M3, IH-14 or IH-9, and it does not challenge the team's genuine passing test results. It demonstrates a source-preservation case those tests do not cover.

**Next useful step:** Billy should fix the export commit protocol and run the new single regression on both platforms, alongside the existing export tests. Then return that commit for a focused R6-B1 closure check. No further redesign of colour handling or the performance counter is requested.

### Verification evidence

| Check | Independent Mac result |
|---|---|
| Current workspace suite, before adding the new test | **507 passed, 0 failed, 2 ignored** |
| Original round-6 review files | Byte-for-byte unchanged |
| Original three round-6 reproductions, run separately | **3 passed** |
| Real-scan checks in the workspace run | Passed using all **21 locally available TIFF samples**; whole-file preservation asserted |
| Three committed golden comparisons | Passed |
| New commit-window reproduction | **1 failed**; export returned success and replaced the original |
| Windows tests and corrected laptop readings | Read from the supplied records; not independently rerun here |

Tests used locked cached dependencies offline, in the optimized development test profile. The sample run used `PE_SAMPLES` to select the owner's local sample folder, and golden regeneration was explicitly disabled. No production source, original project files or sample files were changed. The new reproduction operates solely on generated files in a temporary directory.

## Blockers / Critical Risks

### R6-B1 — P1, still open: the final rename can destroy an original that arrives after the check

**Locations:** [crates/pe-engine/src/export.rs:346](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-response/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:346), final `refuse_the_scan` call; lines 347–350, hook/commit interval; [crates/pe-engine/src/export.rs:433](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-response/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:433), `TempFile::commit` and its replacing rename. The optional hold still uses the original pathname at [crates/pe-engine/src/export.rs:378](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-response/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:378).

**What is fixed:** `refuse_the_scan` now compares the destination with `scan.source.file_id` as well as the current file at `scan.path`. The original renamed-source reproduction, old-path-missing case, before-check replacement and unknown-loaded-identity tests all pass. That is substantive progress.

**What remains:** checking identity and subsequently replacing a pathname are separate operations. If the destination changes between them, the successful check says nothing about the file the rename will remove. The response explicitly acknowledges this interval; it cannot be treated solely as a missing Windows test because the failure is directly reproduced on macOS.

**New deterministic sequence:**

1. Load `scan.tif`.
2. Rename it to `moved-original.tif`, leaving the old pathname absent.
3. Export the in-memory photo to a fresh `export.tif`. This is the moved-scan policy chosen in the response.
4. After the last identity check, move the original from `moved-original.tif` to `export.tif`. The test uses the existing `after_second_check` hook, with no sleeps or probabilistic timing.
5. The final temporary-file rename replaces `export.tif`.

**Observed:** `Ok(())` is returned, but the original bytes are gone from the destination. The test `an_original_arriving_after_the_last_check_is_not_destroyed_at_commit` fails. It models a concurrent filesystem rename landing at that exact point; the production hook is empty, but the same interval exists between the real filesystem calls.

**Why the current Windows test is insufficient for this case:** it verifies that an original still at `scan.path` is held against renaming. Here the original was already moved before export began, so that old pathname is absent and the optional hold has no file to protect. The new test must be run on Windows; this review does not claim a Windows execution result.

**Concrete fix:** make installation of a new export refuse an existing destination **atomically**, rather than performing another identity check followed by an unconditional replacing rename. If a file appears before installation, report a recoverable destination-changed/export-conflict result and preserve it. Platform-specific no-replace installation or an equivalent atomic filesystem primitive is appropriate.

If replacing a pre-existing, user-approved export remains supported, use a replacement protocol that preserves the displaced file until its identity has been validated and cannot overwrite a different file that arrives during the operation. A safe interim Stage 1 policy is to require a fresh filename and use atomic no-replace installation. A check followed by deletion or another replacing rename retains the same flaw.

The decision to allow a moved scan to export elsewhere is reasonable: the pixels come from memory. I do not require a blanket source-changed refusal solely because it moved. The condition is that the commit must preserve the original even if the destination changes.

**Acceptance before sign-off:**

- The supplied new regression passes unchanged on macOS and Windows.
- A new non-source destination arriving in the same interval is preserved too, with a recoverable conflict.
- The existing source-identity, aliases/links, pre-check replacement, unknown-identity and moved-scan-to-unrelated-output tests remain green.
- Cancellation and any replacement/rollback path preserve all existing file bytes and clean up only export-owned temporary files.

This is a continuation of the original source-preservation blocker, not a new formatting, style or speculative security finding. The data-loss sequence is demonstrated.

## Moderate Improvements

### R6-M1 — core defect closed; diagnostics/retry hardening remains a Stage 2 item

[crates/pe-app/src/display_profile.rs:22](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-response/PhotoEditor-stage-1-foundation/crates/pe-app/src/display_profile.rs:22) now accepts a parsed screen profile only after both grey-working-to-RGB and RGB-working-to-RGB output conversions can be constructed. The check runs on the worker. The original tile-rendering reproduction passes; greyscale profiles fall back to sRGB, while usable RGB profiles are retained.

I accept the recorded early-Stage-2 disposition for the silent fallback and deterministic tile-error retry handling. They remain useful diagnostics/recovery work, rather than a reason to reject this specific profile fix. Keep that item in the handover and resolve it before broader display/hardware testing. This closure does not assert that every possible tile error has been eliminated.

### R6-M2 — closed

[crates/pe-app/src/debug.rs:127](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6-response/PhotoEditor-stage-1-foundation/crates/pe-app/src/debug.rs:127) pairs consecutive frames before filtering gaps by the time at which they ended. The original 1.5-second reproduction and the new boundary/aged-out cases pass. The separate frame-count semantics remain intact.

The supplied records now include the requested laptop repeat using the corrected readout: 60–61 frames/s and 18–42 ms longest gaps while dragging; 61–62 frames/s and 26–64 ms gaps during the export check. I accept this as the team's updated measurement evidence. I did not reproduce those hardware measurements, and the brief's distinction between automation readings and Ste's visual judgement remains relevant.

No additional confirmed P2 finding is added in this focused check.

### Engineer handoff

The pack includes the full/plain reports, the passing workspace and original-regression logs, and one new standalone engine test:

`crates/pe-engine/tests/review_round6_signoff.rs`

It reuses the repository's existing `tests/common/mod.rs` and adds no dependency.

~~~sh
cargo test -p pe-engine --test review_round6_signoff --locked -- --nocapture
~~~

Expected at this snapshot: **1 failure, exit code 101**. After the commit fix: pass, followed by the existing export/source-preservation tests and platform verification. The 507-test green result was obtained before adding this target, so it does not include the newly demonstrated case.

## What Looks Good

- The team retained all original regressions unchanged and mapped the requested acceptance cases to concrete tests.
- The moved-source identity comparison fixes the reported before-export failure and retains conservative protection of the old pathname.
- The unknown-loaded-identity test demonstrates safe refusal for the existing-destination case it covers.
- The screen-profile validation checks actual transform construction, and the frame-gap fix matches the intended measurement.
- The response is candid about the remaining commit interval and deferred diagnostics. The next change can stay narrowly focused on that interval.

**Sign-off remains held on R6-B1 alone.** The two smaller defects need no further fix verification beyond the documented Stage 2 follow-up.
