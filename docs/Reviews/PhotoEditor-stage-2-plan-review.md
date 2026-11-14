# PhotoEditor — Independent Stage 2 plan review

**Date:** 14 November 2026  
**Snapshot:** `38c27926783464d2eaddcaefca527623e7d2bfd7`, branch `stage-2-tone-colour`  
**Archive SHA-256:** `45050906ba0cdf6c249c084e9b67a158fad90222dd00270d3535a7e73e5fc8af`  
**Plan:** `docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md`

## Executive Summary

**Plan-readiness score: 7/10. Decision: revise before signing off the full Stage 2 build. Stage 1 remains accepted at 8/10.**

The plan is substantially stronger after its in-house review. It carries all four Stage 1 conditions into Tasks 1–2, protects old edits through explicit migration fixtures, preserves the export cleanup rule, and puts real redraw measurements before panel work.

Two blockers remain: the uniform tone table cannot meet its stated accuracy with a practical size at valid high-gamma settings, and the new thumbnail deletion boundary can follow a linked parent outside the intended cache. Five further corrections are needed in the numerical, redraw, asynchronous-tool and test contracts. These are findings about the proposed design; no Stage 2 implementation exists yet.

**Next useful step:** revise the affected tasks and their acceptance tests, then return the document-only revision for a focused check. Resolve S2-B1 before Task 7 and S2-B2 before enabling Task 19's deletion. Disabling or deferring the cache trim is a valid way to remove that blocker while retaining the rest of Stage 2. The export/display-condition work in Tasks 1–2 remains a sound starting point once the plan is approved.

### Scope and evidence

I read the full 1,037-line plan, its in-house review, the relevant design sections and the foundation code it depends on. Every file under `crates/` is byte-identical to the accepted Stage 1 archive reviewed previously. No production source was changed.

The handoff contains a standalone probe script and recorded results for four checks: tone-table error, the luminance-rescale singularity, parent-link filesystem resolution, and generation-timeout starvation. They model the plan's specified formulae/rules; they are **not failing tests of a built Stage 2 application**. The parent-link check used real filesystem metadata in a disposable directory and deleted no candidate file. The timing check is a deterministic model, not a measured application benchmark.

The previous independent Stage 1 result remains **518 passed / 0 failed / 5 ignored**. It was not rerun or represented as Stage 2 validation in this review. No Stage 2 runtime, Windows benchmark or new golden render was available to verify.

## Blockers / Critical Risks

### S2-B1 — P1: the tone table's accuracy/size strategy is not viable

**Location:** Task 7, [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:468](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:468) and [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:474](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:474); its test at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:482](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:482). This is the remaining part of in-house A3/R-C10.

**Cause:** indexing by perceptual value improves the approximation but does not remove the singular slope of `x^(1/gamma)` at black. The proposed 4,097-entry uniformly spaced table, with linear interpolation, still misses the relaxed near-black tolerance substantially.

**Concrete counterexample:** enable only master Levels, with input/output endpoints 0 and 1 and gamma **9.99**. At perceptual input `1/8192`, halfway through the first table interval:

| Quantity | Value |
|---|---:|
| Exact Levels result | 0.40576004 |
| Interpolated table result | 0.21745651 |
| Absolute perceptual error | **0.18830353** |
| Plan's near-black allowance | 1/255 ≈ **0.00392157** |

This error is about **48 times** the already relaxed allowance. Merely growing a uniform table is not a practical remedy: the same first-interval midpoint bound requires roughly **2.57 × 10²⁰ intervals** for this single valid setting. That is about 10²¹ bytes for one f32 table. Composed per-channel/master operations also need consideration.

**Impact:** Task 7 has no feasible size-selection rule as written. An implementation can silently produce wrong shadows, miss redraw/build-time targets, or exhaust memory while trying to satisfy the instruction to grow the table.

**Concrete fix:** specify a bounded algorithm before implementation: for example, evaluate the difficult Levels portions analytically and use tables only where their error is bounded, or use segmented/adaptive knots around all composed breakpoints. Give compilation a memory/time limit and a safe exact fallback when that limit is reached. Do not leave unlimited uniform growth as the fallback.

**Required checks:** include the exact case above, samples inside the first interval rather than only on table knots, non-grid black points, both Levels gammas at their extremes, and close/steep curve points. Assert both the error bound and the maximum compiled memory/build time. The supplied `table` probe reproduces the counterexample without any colour-library assumption.

### S2-B2 — P1: checking only the final cache directory does not fence deletion

**Location:** Task 19, [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:946](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:946)–the rules following it, and the proposed test at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:958](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:958). This is a gap in in-house R-C9.

**Cause:** `symlink_metadata(<cache>/thumbs)` checks the final component, while path resolution can already have followed a link/junction in `<cache>` or an earlier component. An absolute path supplied by the system does not guarantee that its components are ordinary directories.

**Concrete case:** the configured cache path is a link to another directory containing a real `thumbs` subdirectory and regular files named as 32 hexadecimal characters plus `.jpg`. The plan's final-directory and candidate-file checks both pass, yet the candidates resolve under the redirected directory. Once over budget, those files would be selected for deletion. The supplied `cache_parent` probe demonstrates those metadata facts with no rename race and no candidate deletion.

**Impact:** a new automatic deletion feature can remove matching files outside the intended owned cache. The current static tests cover a linked `thumbs` directory, but not a linked parent. Separate check-then-delete path operations also leave directory-substitution races.

**Concrete fix:** either defer automatic trimming, or define an owned-directory protocol: reject unapproved link/reparse components, acquire/verify the cache directory through a trusted root, and enumerate/delete relative to that held directory with platform-appropriate protections. A further pathname check immediately before unlink is insufficient. Keep the non-recursive/name/type fences as additional restrictions.

**Required checks:** linked cache parent and intermediate ancestor; the existing final-directory/file link cases; a directory swap between inspection and removal; Windows junction/reparse equivalents. All outside targets must survive. Keep this as a Stage 2 cache change; export's accepted cleanup rule remains unchanged.

## Moderate Improvements

### S2-M1 — P2: define a non-singular luminance-preservation rule

**Location:** Task 6, [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:390](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:390)–[docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:399](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:399); the linear-in/out API at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:405](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:405) and encoded pipeline order at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:465](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:465).

Saturation is defined in encoded values followed by a linear rescale to restore Y. The usual multiplicative correction `Y / Y_candidate` is undefined at black and singular for some allowed negative working values. For working RGB `[0.68, -0.25, 0.58]`, input Y is **0.017923**. The proposed saturation operation makes candidate Y cross zero near saturation **+12.14981**. Only 0.01 either side gives correction factors of roughly **+1041** and **−1041**. This is not a rounding-only issue; an arbitrarily small slider change can produce huge, sign-flipped output. Black gives 0/0 without a special rule.

**Fix:** define the zero/near-zero and negative-luminance policy explicitly. A division-free correction along the neutral axis is one option to assess; a specified safe fallback is another. State toning's behaviour for black, negative and above-white Y as well. Reconcile `saturate`'s linear-in/out signature with Task 7's encoded position so it cannot be double-encoded/decoded.

**Tests:** independent finite-output and continuity checks across the zero-denominator case, black, zero-Y chromatic pixels, negative values and above-white values. Comparing the compiled stage only with a reference implementing the same singular formula will not establish this property. The supplied `saturation` probe records the crossing in double precision, not an implementation-specific f32 failure.

### S2-M2 — P2: the 150 ms timeout can recreate redraw starvation

**Location:** Task 9, [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:549](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:549) and [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:571](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:571). Existing discard behaviour: [crates/pe-app/src/worker.rs:665](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/crates/pe-app/src/worker.rs:665) and [crates/pe-app/src/worker.rs:1154](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/crates/pe-app/src/worker.rs:1154).

Starting a new generation at 150 ms still discards unfinished work from the old generation. With a continuously changing document and one visible tile taking 200 ms, every completion arrives after its generation has been superseded. The stated rule can therefore present **zero completed generations during the drag**. The planned 30 ms test does not cover that branch. Coarser-level performance fallback does not itself specify a liveness rule.

**Fix:** keep a renderable snapshot alive until it can be presented, coalescing newer documents into one pending snapshot. Use a timeout to trigger a coarser pending render or another explicit recovery path, while retaining useful in-flight progress. Photo/profile/layout changes still need immediate invalidation. Define “fully drawn” at presentation, including GPU uploads.

**Tests:** a tile slower than the timeout, mixed fast/slow tiles, an upload backlog, and release during rendering. Assert progress while dragging and eventual presentation of the latest document. Retain the real 15/30 updates-per-second benchmarks separately from the liveness test. The `pacing` probe is a model of the currently specified timeout plus Stage 1's discard rule.

### S2-M3 — P2: asynchronous samples need interaction identity as well as document identity

**Location:** Task 12, [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:709](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:709)–[docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:720](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:720); Task 14, [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:787](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:787)–[docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:795](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:795).

Photo/version/document checks do not distinguish interactions on the same unchanged document. A sample may finish after Esc, after the curve channel changes, or after an on-image drag has ended. Those actions need not change any of the three checked identifiers. `SamplePurpose::CurvePoint` also does not capture the selected channel, and sample messages have no sequence number to enforce “latest marker only.”

**Fix:** carry a request sequence and tool-interaction token, plus the captured channel and drag token where relevant. Cancel/invalidate the interaction on Esc, tool/channel change, release, Undo and context changes. Drop replies whose request/interaction is no longer active; a background sample must not begin a drag after its release.

**Tests:** block a sample, press Esc, deliver it and assert no edit; change only the selected channel before reply; release an on-image press before reply; deliver two marker replies out of order on the same document. Existing photo-switch checks should remain.

### S2-M4 — P2: the before-document cache is keyed too narrowly in time

**Location:** Task 17, [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:849](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:849) and [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:856](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:856). Existing viewer identity: [crates/pe-app/src/view/viewer.rs:137](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/crates/pe-app/src/view/viewer.rs:137) and [crates/pe-app/src/view/viewer.rs:352](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/crates/pe-app/src/view/viewer.rs:352).

Building one before document **per after document** stabilises it within a frame sequence, but every tone-drag step creates another after document. Rebuilding a new before Arc at each step changes the pointer identity used by the viewer, even though all before-image settings are unchanged. That conflicts with the promise that a tone drag redraws only the after stream and can consume the split-view budget unnecessarily.

**Fix:** reuse the before document and generation across tone-only changes, keyed by the inputs that actually affect it: photo/opening, film setup, input profile and geometry. Invalidate it when one of those changes. Preserve display-profile invalidation in the render key.

**Test:** make 100 tone changes in split view and assert the before Arc/generation and before-tile render count remain stable after its first draw. Film/profile/geometry changes must invalidate it. The existing `the_before_document_is_built_once` test should exercise multiple after documents.

### S2-M5 — P2: make the exact-output test consistent with FastDisplay

**Location:** Task 8, [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:518](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:518); Task 9, [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:569](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:569) and [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:577](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:577). Existing quantisation: [crates/pe-color/src/quantize.rs:50](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-review/PhotoEditor-stage-2-plan/crates/pe-color/src/quantize.rs:50).

Task 8 requires exact display/export bytes because both use the same transform. Task 9 permits a different display transform within half an 8-bit step, and updates only identity display hashes. A sub-half-step difference can cross a rounding/dither threshold and change an output byte. That tolerance therefore does not preserve the exact non-identity test's premise. Passing a finite probe grid also establishes only the tested accuracy, not exact agreement for every future pixel/profile.

**Fix:** keep exact equality for the shared tone/working-data path and for the Little CMS reference display path. Give the FastDisplay path its explicitly approved numerical and quantised-output error contract, tested independently on tone-enabled images as well as identity images. Continue freezing export/preview outputs. If exact displayed bytes remain mandatory, FastDisplay must actually provide them or be excluded.

**Tests:** enabled/disabled fast-path runs; non-trivial tone; values around quantisation thresholds; grey and RGB output; the supported sampled/matrix profiles and refused profiles. Re-baselining an identity hash alone does not resolve the two competing contracts.

### Disposition of the four Stage 1 conditions

| Condition | Plan assessment |
|---|---|
| **S2-F1 — confirmed destination identity** | Task 1's explicit Absent/Confirmed state, worker check, typed re-confirmation and queued-change tests address the required workflow. |
| **S2-F2 — incomplete-copy recovery** | Task 1 records creation/truncation outcome and gives a recovery path. Preserve the planned distinction between no file created, an empty file and a partial file. |
| **S2-F3 — backup exhaustion/storage** | Early availability check, final no-replace operation and explicit exhaustion message meet the condition. The early check remains advisory; commit must still be safe under a race. |
| **R6-M1 remainder — diagnostics/retry** | Task 2 separately tracks fallback reason and tile failure, with bounded retries per generation and reattempt after change. Carry stream identity into failures in Task 17 as planned. |

These conditions are **properly planned**, not implemented or closed yet. Their code and platform evidence must be reviewed at the milestone. No earlier deferred OneDrive/CI item is promoted to a new blocker here.

## What Looks Good

- **Migration protects the existing investment.** Task 3 explicitly reads format 2 through the validated profile-table reader, uses a genuine Stage 1 fixture, checks format 1, and observes how the old app refuses format 3.
- **Untrusted lists are bounded during parsing.** Moving the helper into the engine allows the curve type itself to enforce its limit; the allocation test measures the parse rather than fixture construction.
- **Identity preservation has real guards.** Frozen Stage 1 golden files, pre-change per-OS hashes and selective regeneration protect exports/previews from accidental baseline replacement. S2-M5 concerns the optional display approximation's contract.
- **Channel-count changes reach the app and export.** The plan covers toned grey, true one-channel B&W, profile selection, neutral output and both app export callers.
- **Interaction safety has a strong base.** Drag tokens, cancellation on Undo/context changes and separate before/after streams address the earlier cross-context failures. S2-M3/M4 complete their lifetime rules.
- **The implementation order exposes performance risk early.** The Levels milestone and real worker/viewer benchmarks precede Curves and full panel investment, with explicit memory/export targets.
- **File handling improves on the foundation.** The export-owned temporary rule stays intact; new presets have byte/list caps and no-replace saves. The new cache deletion feature needs the stronger boundary in S2-B2.
