# PhotoEditor — production-readiness review, round 5

**Review date:** 13 November 2026  
**Snapshot:** stage-1-foundation, `e2d902debf9a9c8517ada91f49ba39076e7f0454`  
**Archive SHA-256:** `5e214965c514201416b3973712a042b64270c1458c3acfcbef52fb2eb5d58b2a`

## Executive Summary

**Score: 7/10 for the reviewed headless foundation. Decision: conditional GO for the next phase; unconditional foundation sign-off is not yet justified.**

The persistence, asynchronous ownership and profile-storage changes materially improve this foundation. The previous critical save-ordering and counter-overflow findings are closed in this snapshot. I found **no new confirmed P0/P1 issue** in the reviewed scope, and **three confirmed P2 findings**: incorrect reduced-image colours for some valid RGB profiles, an opening fallback that the renderer does not use, and a sidecar container limit checked after metadata allocation.

**Next useful step:** make a small foundation-fix milestone for R5-M1 and R5-M2, using the supplied failing tests. Once those pass and the separately required Windows Task 1b display gate is recorded as passing, start Task 13b. Address R5-M3 before opening externally supplied sidecars in user testing. Viewer planning can proceed while these fixes are made. This review does not waive the Windows gate.

The score covers the Rust workspace's colour transforms, scan-loading and memory paths, the nonvisual session/save flow, changes since `33dd111`, and format-2 migration. It is **not a release score for the finished application**. The window/viewer, panels, TIFF writer and complete export flow are explicitly outside this review. A change from a previous whole-product score should not be read as a directly comparable numerical improvement.

**Independent verification on macOS/aarch64:**

| Check | Result |
|---|---|
| Existing workspace suite, before adding review tests | 327 passed, 0 failed, 2 ignored |
| Manually run ignored 16-bit colour precision measurement | Passed; recorded precision limits corroborated |
| New focused review tests | 1 positive control passed; 3 reproductions failed as expected |
| Windows execution and live CI status | Not independently verified |
| Real sample scans | Unavailable in the supplied archive; sample-dependent checks did not exercise them |

The full suite used the locked dependencies offline. Test failures below were reproduced in an extracted copy; no production source or original project files were changed. The supplied briefs and handover were treated as review context, not as authority to implement, commit or push changes. Formatting, lint and licence checks reported by the team are not counted here as independent correctness verification.

## Blockers / Critical Risks

**No new confirmed P0/P1 blocker was found in the reviewed headless scope.** I found no additional demonstrated edit-loss path, panic from a valid persisted counter, or security breach. This is a bounded code review and test result, not proof that every failure mode is absent.

The two colour-path defects below prevent an unconditional claim that the foundation reliably displays every supported input. Their severity is P2 because the reproductions demonstrate incorrect output or a recoverable tile error, rather than source corruption, edit loss or a process crash.

## Moderate Improvements

### R5-M1 — P2: one neutral-ramp curve is incorrectly used for all RGB channels

**Location:** [crates/pe-engine/src/linearize.rs:80](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-engine/src/linearize.rs:80), `Tables::from_profile`; [crates/pe-engine/src/pyramid.rs:214](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-engine/src/pyramid.rs:214), the per-channel reduction loop.

**Cause:** the linearizer transforms a neutral RGB ramp and collapses its three outputs to one luminance curve. The pyramid then applies that same forward/inverse curve to every channel. An ordinary matrix RGB profile can have distinct red, green and blue tone-response curves. A common curve cannot correctly linearize and re-encode all three. This is separate from the documented approximation for LUT profiles.

**Reproduction:** the supplied test derives a valid matrix profile from the committed Adobe RGB fixture, with channel gammas 1.8, 2.2 and 2.6. It builds the first reduced level of a 1024 × 2, 16-bit black/white checkerboard. The reference transforms the original pixels to working space and averages there; the actual result transforms the reduced pixel to that same space.

| Working-space channel | Reference average | Current reduced image |
|---|---:|---:|
| R | 0.5000004 | 0.5243347 |
| G | 0.4999999 | 0.4901589 |
| B | 0.4999908 | 0.4300733 |

An otherwise identical equal-curve control passes. The error can therefore produce a visible colour shift when zooming out with an accepted custom matrix profile; level-zero colour conversion is not the failing component.

**Concrete fix:** use channel-specific forward and inverse curves for matrix profiles, retaining the shared-curve fast path when they are equal. Alternatively, reduce bounded tiles/bands through the complete working-space transform. Preserve the design's bounded memory use; a full floating-point copy of the scan is unnecessary.

**Acceptance:** `matrix_profile_with_unequal_curves_is_averaged_in_linear_light` passes alongside the equal-curve control. Extend coverage to 8-bit samples and odd edges, and explicitly distinguish matrix-profile accuracy from the accepted LUT approximation.

### R5-M2 — P2: opening uses a fallback profile, but rendering retries the rejected one

**Location:** [crates/pe-app/src/worker.rs:657](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-app/src/worker.rs:657), `run_load`; [crates/pe-engine/src/render.rs:171](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-engine/src/render.rs:171), `Renderer::input_profile`.

**Cause:** when the stored profile is incompatible with the scan, `run_load` resolves an `Auto` profile through a temporary document. That fallback builds the pyramid, but the original document is retained in `PhotoState`. The installed renderer resolves the original profile again and fails. The successful load therefore does not imply that even a level-zero tile can be drawn.

**Reproduction:**

1. Create an RGB scan with a saved sRGB input choice.
2. Replace that scan at the same path with a greyscale scan, retaining the old sidecar.
3. Open it. The load succeeds through the automatic greyscale fallback.
4. Request a display tile using the installed photo/document.

The request returns `Color(Mismatch("a black-and-white image needs a greyscale profile"))`. This is a legitimate changed-source recovery case: the old profile was valid when the edits were saved.

**Impact:** the mismatch/recovery view can have a successfully opened photo with missing tiles. The renderer and pyramid also disagree about the effective profile. No source-file modification or edit loss was demonstrated.

**Concrete fix:** represent the effective fallback explicitly and use it consistently in rendering, pyramid rebuilds and previews while the stored choice awaits resolution. Preserve the original edits and explain the fallback; opening must not silently persist a replacement profile. A deliberately recoverable refusal before reporting a successful load is another coherent policy, but the current half-fallback is not.

**Acceptance:** `fallback_profile_used_during_open_is_also_used_by_the_renderer` passes for the intended fallback policy. Add the opposite channel transition and read-only sidecar coverage; confirm opening leaves the sidecar bytes unchanged. Keep the existing changed-source decision/export gate effective.

### R5-M3 — P2: the sidecar entry limit is checked after ZIP metadata allocation

**Location:** [crates/pe-sidecar/src/store.rs:175](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/store.rs:175), `parse`; [crates/pe-sidecar/src/store.rs:291](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/store.rs:291), `load_preview`; limit defined in [crates/pe-sidecar/src/format.rs:34](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/format.rs:34).

**Cause:** both paths construct `ZipArchive` before checking its entry count. The locked ZIP reader builds central-directory metadata during construction, including allocations proportional to the directory count. The application-level 100,000-entry check cannot protect that earlier work. The 16 MiB `edit.json` limit governs a different allocation.

**Reproduction:** a generated container with 300,001 empty entries occupies 30,377,980 bytes. The counting-allocator test observes a **single 43,200,144-byte allocation** during `load_main_only`, before the container is rejected. No entry contents need to be inflated. This measures the largest individual allocation, not total peak memory.

**Impact:** an untrusted sidecar can force work and metadata allocation beyond the declared entry limit. Larger inputs can increase resource pressure; exhaustion is a risk inferred from the allocation path, not a crash demonstrated by this test. The exposure is through local/imported files, not a reviewed network endpoint.

**Concrete fix:** enforce bounded central-directory parsing before building the full archive index, or use a reader that accepts metadata budgets during construction. Validate the raw entry count and aggregate metadata size, including names, comments and extra fields; handle ZIP64 and duplicate names consistently. Share the protected path across normal/backup reads, previews and save preflight.

**Acceptance:** reject this above-limit fixture before proportional directory allocation. The supplied test uses a 16 MiB ceiling for the largest allocation during this rejected load; that is a regression threshold, not an existing whole-application memory guarantee. Agree a metadata budget and add forged-count, duplicate-name and long-metadata cases when implementing the fix.

### Verification and engineer handoff

The accompanying ZIP contains three standalone integration-test files, the original-suite log, the independent precision log and the focused regression log. Copy each test into its corresponding crate's `tests/review_round5.rs`; `pe-app` uses the existing `tests/common/mod.rs`. No extra dependencies are required.

Run from the workspace root:

~~~sh
cargo test -p pe-app -p pe-engine -p pe-sidecar --test review_round5 --locked --no-fail-fast -- --nocapture --test-threads=1
~~~

On the reviewed snapshot this produces **1 pass and 3 failures** across three test targets. These failures are intentional evidence, not a green test pack. After fixing the findings, all four should pass, followed by the full workspace suite on both supported platforms. If an explicit load-refusal policy is chosen for R5-M2, adapt that test to verify the recoverable refusal instead.

To justify a higher foundation score, close these specific defects, record the Windows display gate, and rerun the omitted real-scan checks with the sample set. Merely adding more passing unit tests would not resolve the demonstrated failures.

## What Looks Good

- **Earlier critical fixes hold.** Save ordering now preserves the carried counter floor across reloads, and persisted counters are bounded with safe save refusal on exhaustion. The round-4 regression and follow-up cases pass. Relevant components: [crates/pe-app/src/photo_state.rs:556](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-app/src/photo_state.rs:556), `SaveQueue` and sidecar validation.
- **Asynchronous profile selection is substantially safer.** Request/context invalidation covers superseded reads, version changes, undo and the “change away, then back” case. Completion checkpoints make the regression tests deterministic. Component: [crates/pe-app/src/session.rs:427](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-app/src/session.rs:427) and its profile-result/action handling. R4-M2 can be closed for this snapshot.
- **Profile storage now addresses both memory and disk duplication.** Shared `Arc<str>` payloads avoid copying large custom profiles through history/snapshots. Format 2 writes distinct profile data once and validates references strictly. Format-1 migration reads a typed representation, and the existing migration/backup tests pass. Components: [crates/pe-sidecar/src/format.rs](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/format.rs) and [crates/pe-sidecar/src/migrate.rs:14](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/migrate.rs:14). R4-M1 can be closed; R5-M3 concerns container metadata, not profile deduplication.
- **The native colour-transform and quantization layer is well implemented in the reviewed paths.** Transform reuse, channel validation, deterministic dither and band/tile consistency have meaningful coverage. The independent full-range 16-bit measurement matched the recorded limits: the worst Adobe RGB threshold was 120 versus the permitted 128, and worst error 19 steps versus 32. No additional finding is raised against `pe-color` itself; R5-M1 is an engine reduction issue.
- **Scan memory ownership is deliberate.** The ledger reserves pixel work before allocation and releases it with the owning buffers; source loading uses a single read-only handle with change checks. The large-LZW allowance follows the cached buffer's lifetime. Components: [crates/pe-engine/src/memory.rs:37](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-engine/src/memory.rs:37), `scan.rs` and `source.rs`. This does not imply that all nonpixel allocations, such as ZIP metadata, share that budget.
- **The save flow has substantive recovery tests.** A single writer owns submitted snapshots; retries/held failures, acknowledgements, reload and close decisions are exercised end to end. The autosave regression confirms a finished background rebuild no longer postpones an already armed save. Components: [crates/pe-app/src/save_queue.rs:216](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5/PhotoEditor-stage-1-foundation/crates/pe-app/src/save_queue.rs:216), `disk_writer.rs` and `Session`.

The focused fixes can be made without redesigning the headless foundation. The remaining work is concrete and testable.
