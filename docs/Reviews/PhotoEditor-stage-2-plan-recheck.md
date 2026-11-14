# PhotoEditor — Stage 2 plan recheck

**Date:** 14 November 2026  
**Reviewed snapshot:** `a5f57cc6d1a6352ebee20a1f72877e41a2d07a46`  
**Archive SHA-256:** `192e68d47c4b357e1bc01061576a1a8b66313fbde787cd42e32a2a2e411d56e7`  
**Plan:** `docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md`

## Executive Summary

**Score: 8/10 for plan readiness. Decision: ACCEPT WITH CONDITIONS. Building can start with Tasks 1–3; incorporate the three amendments below before their dependent tasks.**

The revision removes the two P1 design blockers: there is no growing Levels/Curves table, and automatic thumbnail deletion is deferred. Direct f64 per-channel evaluation has bounded storage; its real speed is deliberately tested before panels. The revised saturation/toning equations remove the division singularity. The before-image cache key and separate FastDisplay accuracy contract address their earlier findings.

Three P2 conditions remain: an end-to-end accuracy test that can pass a visibly different near-black result, a missing terminal-failure transition in redraw pacing, and a release rule that unintentionally cancels ordinary asynchronous eyedropper clicks. These are targeted changes to the build contract. **Stage 1 remains accepted at 8/10.**

**Next useful step:** record these amendments in the plan at the start of the build. Resolve the numerical policy before Tasks 4/7, failed-tile pacing before Task 9, and click-versus-drag lifetime before Tasks 12/14. Then work towards the existing Levels milestone at the end of Task 12 and return implementation tests plus Mac/Windows performance readings for review.

### Scope and evidence

This is the requested focused check against S2-B1, S2-B2 and S2-M1–M5. The response was checked against the revised task text and the existing worker/viewer code, rather than accepted as proof of implementation.

All **131 files under `crates/`**, plus `Cargo.toml`, `Cargo.lock` and the toolchain file, are byte-identical to the previous review snapshot. All archived files remain unchanged after this review. No Stage 2 implementation exists, so no Stage 2 application test or performance pass is claimed. The previous Stage 1 suite was not rerun for a document-only revision.

The attached standard-library probe script checks the revised mathematical and state-machine contracts. Its saturation sweep is a double-precision model; it does not validate a future f32/vibrance implementation. The scheduling and click checks are models, not application regression tests.

## Blockers / Critical Risks

**No P1 blocker remains against starting the staged build.**

| Previous finding | Recheck disposition and evidence |
|---|---|
| **S2-B1 — impractical tone table** | The growing table is removed at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:501](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:501). Direct f64 Levels/Curves evaluation, at most four small solved splines, and explicit memory/build-time tests are a sound bounded alternative. The original perceptual-input example now gives **0.40576004** directly. End-to-end numerical acceptance still needs condition S2-B1-R1 below. |
| **S2-B2 — cache deletion boundary** | **Closed by deferral**, at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:1024](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:1024) and [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:1078](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:1078). Task 19 no longer contains the trim, its deletion rules or its tests. The global constraint at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:32](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:32) preserves the existing export temporary ownership rule and adds no new deletion feature. This is removal of risky scope, not a passing implementation of a safe trimmer. |

The response's exact-calculation choice is acceptable in principle. Its per-pixel powers may be expensive on the laptop; that is now an explicit measurement risk, with a stop/report gate at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:641](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:641). The claimed microsecond spline build and target redraw rates remain to be demonstrated by the implementation.

## Moderate Improvements

### S2-B1-R1 — P2: backward-error acceptance can hide a large output difference

**Location:** Task 4's f32 encoding interface at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:333](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:333); Task 7's accuracy rule and test at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:511](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:511) and [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:523](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:523).

The same-perceptual-input test is useful and should catch the old tone table and premature rounding between composed Levels operations. The end-to-end rule is different: it accepts any reference result arising from a nearby input. Near an ill-conditioned black point, that reference range can be wide. It does not establish the former output-error limit, and “the most any calculation in floating point can promise” is too broad: retaining more precision before Levels can materially improve the result.

**Concrete model:** use master Levels with gamma 9.99, white 1, and black `f32(17/255)` = **0.06666667014360428**. For linear pixel **0.005605392158031464**:

| Calculation | Value |
|---|---:|
| Exact encoded input | 0.06666667149454533 |
| That input rounded to the specified f32 return type | 0.06666667014360428 |
| Exact per-channel Levels on the first value | **0.13036924** |
| Exact per-channel Levels on the rounded value | **0** |
| Reference output range allowed by the proposed input tolerance | **0 to 0.30955971** |

An encoding difference of only **1.35 × 10⁻⁹** can therefore cause an output difference of **0.13037 perceptual units**, and the new backward-range check still passes. This is roughly 33 steps on the 8-bit perceptual scale. The check uses exact encode rounded to f32; it does not depend on guessing the future lookup-table implementation.

**Required amendment:** retain the backward-error explanation, but add an explicit forward-output guard for the difficult cases and a precise high-accuracy path when the fast encoding uncertainty straddles a steep boundary. For example, retain/recompute encoding in f64 through the per-channel stage in those regions. Reconcile the guard with the previous near-black allowance of one 8-bit perceptual step, and record measured worst-case output errors. The backward envelope alone must not certify output accuracy.

**Completion tests:** the case above, both sides of UI-grid and non-grid black points, and composed channel/master Levels. Compare against exact encode plus the independent f64 per-channel reference, report forward error, and include the high-accuracy path's cost in Task 9. Keep identity export/preview hashes unchanged. This is a precision/acceptance condition, rather than a return to unbounded table growth.

### S2-M2-R1 — P2: a terminal tile failure must release the pacing gate

**Location:** Task 2 at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:241](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:241) and Task 9 at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:591](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:591)–[docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:599](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:599).

The revision fixes the old 150 ms supersession loop: successful generations survive until their tiles are uploaded and presented. The 200 ms-tile, upload-backlog and release tests are meaningful additions.

However, Task 2 intentionally suppresses a failed tile for the rest of its generation. Task 9 permits the next generation only when **every** visible tile has been uploaded and drawn. A terminal failed tile can never meet that condition. The new document that could make it succeed then waits behind the failed generation. A release also has no defined escape if the current generation must finish first.

**Required amendment:** define separate successful presentation and terminal completion. A frame may resolve its visible set through uploaded tiles plus explicitly failed tiles, showing the diagnostic/placeholder; a terminal failure must not prevent the latest document from starting. Keep success and error accounting distinct so the redraw readout does not count a failed frame as a fully successful redraw. Define release/Undo/context-change behaviour on that state explicitly.

**Completion tests:** let one visible tile fail permanently, queue a newer tone document, and assert the newer generation starts and can succeed without a photo switch. Repeat with release and Undo while the failure is present. Assert bounded retries, a visible diagnostic and no false successful-presentation count. Existing no-abandonment tests should remain green.

### S2-M3-R1 — P2: release cancellation must distinguish a drag from a committed click

**Location:** `ToolUse` definition at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:771](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:771), rejection rule at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:781](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:781), and eyedropper behaviour at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:793](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:793).

Tool-use identity, sequence numbers, captured curve channels and pre-opened drag tokens address the earlier same-document cancellation problems. The new rule nevertheless ends a `ToolUse` on “the release” for every purpose. For an ordinary eyedropper click, a worker result arriving after mouse-up is normal: choose the tool, click, release, then receive the sample. The blanket release rule drops that valid click. It also conflicts with the separate statement that Esc or another tool ends the eyedropper.

**Required amendment:** make lifetime purpose-specific. A provisional on-image curve drag requires the press still to be held when its initial sample arrives, as planned. A committed eyedropper click may complete after mouse-up while its tool/request/context remains valid. Esc, tool/channel/context changes and superseding requests must still cancel appropriately. Curve-marker lifetime should follow its hover/tool state rather than an unrelated mouse release.

**Completion tests:** delay a Levels eyedropper sample until after a complete click and assert exactly one edit; do the same for a Curves eyedropper. Then repeat with Esc/context change and assert no edit. Keep `a_curve_press_released_before_its_sample_adds_nothing`. These two release cases must intentionally have different outcomes.

### Disposition of the other corrections

| ID | Result |
|---|---|
| **S2-M1 — singular luminance rescale** | **Closed at plan level.** [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:403](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:403) replaces division with an additive neutral shift, and [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:411](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:411) removes toning's rescale and defines below-black/above-white behaviour. The five-pixel saturation model, swept through 20,001 settings per pixel, remains finite and continuous, with luminance error below 4 × 10⁻¹⁶ in double precision. The planned f32/vibrance tests still need to run in the implementation. |
| **S2-M2 — timeout starvation** | Successful-render liveness is addressed; terminal-failure condition S2-M2-R1 remains. |
| **S2-M3 — stale interactions** | Identity/sequence/channel protections are addressed; purpose-specific release condition S2-M3-R1 remains. |
| **S2-M4 — before-document identity** | **Closed at plan level.** [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:926](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:926) keys it by actual before-image dependencies and requires the same Arc/generation across tone edits. The 100-after-document test at [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:938](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:938) directly exercises the previous gap. Display-profile invalidation remains separate and correct. |
| **S2-M5 — exact versus approximate display** | **Closed at plan level.** [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:617](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:617) separates the Little CMS exact test from FastDisplay's half-step-before-quantisation/one-step-after-quantisation contract. [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:636](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-plan-recheck/PhotoEditor-stage-2-plan-recheck/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:636) adds tone-enabled, grey/RGB, threshold and rejected-profile cases. Export/preview hashes stay frozen. A finite profile probe remains an empirical check, so validation must cover the enabled input domain. |

The four Stage 1 conditions remain properly assigned to Tasks 1–2. They are planned work, not closed implementation findings. Retain the distinct “no file made / empty file / partial file” copy outcomes and the advisory-versus-final backup-capacity distinction now made explicit in Task 1.

## What Looks Good

- **The response makes concrete design changes.** The infeasible tone table and unsafe new deletion scope are removed.
- **Memory is bounded by settings and small splines.** Cost has shifted to explicit per-pixel work that the pre-panel benchmark can measure.
- **The division-free colour correction has a sound invariant.** Adding a neutral offset restores luminance without the zero-denominator jump.
- **Rendering tests now track presentation.** GPU upload backlog is accounted for, and release/context changes have dedicated tests.
- **Interaction and split-view ownership are clearer.** Tokens, sequence numbers, captured channels and stable before-document identity give the implementation testable rules.
- **Existing-data and output guards remain intact.** Format migration fixtures, bounded reads, original preservation, identity hashes and frozen exports/previews remain in the plan.
- **The Levels milestone is still the right next review point.** It combines real interaction, image output and measurements on both computers before the rest of the interface is built.
