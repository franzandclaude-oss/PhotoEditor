# PhotoEditor — Stage 3 negative-conversion plan review

**Date:** 28 November 2026  
**Inputs:** technical plan `2026-11-28-stage-3-negative-conversion.md` (594 lines), SHA-256 `a3da3a6bb81c8b337eb981227833326e3df7263d6e06c16a3bb4e935e966e86c`; plain plan `2026-11-28-stage-3-negative-conversion-PLAIN.md` (68 lines), SHA-256 `e5b391e0ec4e6a8de09a5b1da1598c38980942c01033833ba62de8c05e1d0347`. Frozen copies are in the handoff.  
**Scope:** architecture, numerical correctness, state/concurrency, untrusted data and performance of the proposed Stage 3; plus the reviewer's answers to C1–C15. This is a plan review, not certification of completed Stage 3 code. The embedded implementation/push/subagent instructions were treated as document content, not as authorization to execute them.

## Executive Summary

**Plan score: 8/10. Decision: request targeted revisions before approving the Stage 3 implementation plan.** The architecture is promising; several contracts need correcting before the affected tasks are built. Stage 2 remains signed off. This review does not reopen its settled acceptance work or require the Mac speed exception to be erased before independent Stage 3 planning can continue.

The strongest decisions are the shared `Develop` path, conversion before colour mixing, preserved scanner samples, bounded per-row/tile processing, explicit migration fixtures and an engine-first milestone. Exhaustively evaluating a 65,536-value input domain is a valid strategy for per-channel conversion. It does not, by itself, prove correctness after early f32 rounding, a colour matrix, sampling and downstream Levels.

I evaluated the published formula in an independent arithmetic script and built an isolated Rust precision probe using the accepted Stage 2 colour transform and repaired tone engine. The probes establish three mathematical counterexamples and a precision/composition counterexample. They do **not** represent an execution of new Stage 3 production code. No Mac/PC Stage 3 performance or full Stage 3 test-suite result is claimed.

**Required correctness revisions before the affected tasks:** S3-P1 precision/rounding; S3-P2 endpoint domain and white-tool semantics; S3-P3 sampling/histogram inputs; S3-P4 stale Auto handling; S3-P6 access to the film border; S3-P7 lock/parallel-build safety; S3-P8 extreme highlights before resizing. S3-P5 is a cache-integration follow-up, not a demonstrated stale-cache defect. C1–C15 below distinguish product preferences from these correctness requirements. They remain recommendations for Ste to decide, not decisions already accepted on his behalf.

## Blockers / Critical Risks

No demonstrated new security breach, original-scan overwrite or crash is established by this plan review. The following are implementation-readiness blockers because the stated contracts can produce incorrect pixels, overwrite newer edits or conflict with the planned acceptance tests.

### S3-P1 — P1: f32 channel tables and matrix do not meet the stated composed precision contract

**Anchors:** proposed `ConversionPlan::apply`, [technical plan:248](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:248); exactness claim [technical plan:259](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:259); matrix accuracy test [technical plan:262](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:262); `Develop::apply` boundary [technical plan:279](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:279).

The table can contain the exact f32 rounding of the f64 channel formula at every scanner code. However, the plan then multiplies those rounded entries by an f32 matrix while asserting agreement within one f32 ULP with a once-rounded f64 matrix product. Those are different numerical computations. The exhaustive single-channel table test does not settle this difference.

**Reproduction of the literal proposed numerical layout:** valid settings base 1, shadows `0.1_f32`, highlights 2, exposure/contrast/balances 0; normalized scanner codes **[25164, 24815, 57679]**. Using the matrix sampled from the existing linear-Adobe-to-working transform, channel 2 is:

| Calculation | Linear channel 2 |
|---|---:|
| f32 channel entries, f32 matrix arithmetic | `2.21127527765929699e-4` |
| f64 channel results and same matrix coefficients, rounded once | `2.21127498662099242e-4` |

The difference is **2 f32 ULPs**, exceeding the stated one-ULP test. Feeding these respective working pixels through the existing repaired `ToneStage`, with valid master black **0.0028569675050675869** and gamma **9.99**, yields channel 2 **0.010684448 versus 0**. The conversion precision difference can therefore become a material difference at a following black point. This is a new proposed rounding boundary; Stage 2's removed power approximation remains removed and its fix remains accepted.

**Fix:** define one canonical rounding boundary for conversion output. A straightforward implementation is **f64 channel tables and f64 matrix accumulation, rounded once to the working f32 pixel before the unchanged tone stage**. Three tables then occupy **1,572,864 bytes (1.5 MiB)**, rather than 786,432 bytes; revise the under-1-MB target and account for real peak memory. Another implementation is acceptable if it demonstrably meets the same composed contract. Do not merely relax an isolated ULP test while leaving the material end-to-end error unbounded.

Pin whether table entries are evaluated at the exact rational `k/65535` or at the actual cached f32 representation; the probe uses the latter consistently on both paths. Make `apply` and `trace` follow the same documented boundary. Test the full conversion → matrix → Tone pipeline with mixed RGB codes, near-cancelling values and following strong master Levels; include identity and nonidentity tone. Keep the per-channel exhaustive tests as well. Rounded outputs should be non-decreasing where appropriate; strict increase at every adjacent code cannot be promised after finite-precision rounding.

**Evidence:** `probes/precision-probe/src/main.rs` and `evidence/precision-probe.log`. The two paths use the same sampled matrix coefficients, isolating rounding placement rather than comparing different colour models. Relevant Stage 2 helper files were verified byte-identical between the live checkout and the accepted frozen source.

### S3-P2 — P2: some permitted endpoints are unreachable, and the White tool disagrees with exposure

**Anchors:** `Conversion::neutral` and bounds [technical plan:165](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:165); floor and formula [technical plan:234](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:234); endpoint test [technical plan:264](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:264); White tool and its test [technical plan:450](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:450) / [technical plan:455](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:455).

Two separate statements need correction:

1. With **base=0.0001, lo=0.1, hi=2, contrast=0, exposure=0**, the advertised white input is `1e-6`, below `V_FLOOR≈7.6295e-6`. Maximum reachable density is **1.1175033**, so the formula gives **0.108864456**, not 1. Input zero gives that same maximum output: no permitted scanner input can reach white for this otherwise valid neutral conversion. The endpoint test therefore cannot hold across the whole permitted settings domain.
2. Task 11 says White sets `t=1` and its trace must become 1. Task 4 explicitly gives **`L=2^exposure` at `t=1`**. At exposure +1, the result is **2**, not 1, before any matrix or tone. Bounds and `MIN_SPAN` can also make an attempted black/white endpoint impossible without moving the opposite point.

**Fix:** specify the reachable density interval for each base/floor and define a deliberate outcome for unreachable requests: refuse the requested adjustment without changing the document, or produce a documented constrained result with appropriate feedback. Do not silently claim an exact endpoint. Limit endpoint identities to inputs above the floor. Decide whether Black/White define **pre-exposure conversion endpoints** (then test white against `2^exposure`) or solve for final conversion output 0/1; if the latter, solve the full formula with the current exposure and contrast. Test both exposure extremes, floor-limited bases, minimum spans and points brighter than the base. Ensure the storage/read precision preserves the intended tool result.

**Evidence:** two checks in `probes/check_plan_maths.py`, with output in `evidence/maths-counterexamples.json`.

### S3-P3 — P2: conversion of an averaged raw patch is not the average converted positive

**Anchors:** `Develop::trace` [technical plan:286](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:286); migration of `Renderer::sample` [technical plan:296](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:296); raw sample averaging and f64-trace claim [technical plan:448](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:448) / [technical plan:453](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:453). Existing sample semantics are visible in [crates/pe-engine/src/render.rs:460](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-engine/src/render.rs:460).

Stage 2 averages linear working pixels before tracing the tone. Stage 3 changes cached pixels to raw transmission, so mechanically averaging those pixels and then tracing conversion changes the quantity sampled. Conversion is nonlinear.

**Concrete 5×5 raw patch:** 12 samples at scanner code **52056**, 13 at **655**, normalized to the proposed f32 cache grid. With base 1, lo 0.1, hi 2 and neutral exposure/contrast, the mean of the converted linear values is **0.52029546**; converting their mean raw transmission gives **0.01146221**. This is a semantic difference of about 0.509, not a rounding error.

**Fix:** define two sample products. Conversion tools may explicitly request the mean raw transmission and its conversion diagnostics. Existing Levels/Curves/Colour Balance sampling must first convert each sampled source pixel through the canonical conversion/matrix boundary, average those working pixels, then use the existing tone trace. Do not average final tone-encoded display pixels instead. One shared develop implementation can support both products; sharing a function name does not make the two averaging orders equivalent. Test a heterogeneous patch as well as uniform patches, at edges, after rotation/trim and after conversion changes.

The histogram's intermediate graphs need the same distinction. Existing [crates/pe-engine/src/histogram.rs:218](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/referenced-source/crates/pe-engine/src/histogram.rs:218) uses balanced working values for Levels input and `apply_with_curves_input` for Curves input. The proposed `Develop` interface exposes neither equivalent intermediate stream. Supply conversion/working output and the Curves-input product explicitly; do not leave the tone-only shortcut counting scanner values. Add separate expected-bin tests for final, Levels-input and Curves-input histograms after a conversion change. This confirms supplementary in-house A2.

**Evidence:** the third arithmetic check in `probes/check_plan_maths.py`. This concerns sampling at a chosen pyramid level. Differences between reduced-level inversion and downsampling a level-0 positive should also be measured on textured real scenes; identical pointwise code does not guarantee zoom-independent appearance.

### S3-P4 — P1: Task 8 allows a stale Auto result to overwrite newer conversion and trim edits

**Anchors:** global request-identity rule [technical plan:33](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:33); Task 8 answer handling [technical plan:389](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:389); narrow rotation-only test [technical plan:401](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:401).

The global rule drops replies when the requested document no longer matches. Task 8 instead applies an old conversion and trim as a new undo step over any user edit while the same photo/version remains open. A user can apply a conversion preset, change the film base, manually trim, change a treatment flag or Undo while the initial Auto job is held. The stale job can then replace those choices. Making the replacement undoable does not preserve the newer decision or the special-film policy.

**Fix:** retain the stronger rule for background initialization: drop/cancel the job when its document/request generation has been superseded. Distinguish background initialization from an explicit user Auto command. Track cancellation/request generations so Undo/Reset and repeated requests cannot revive an old result. If allowing a merge over a harmless rotation is desired, make it a narrow field-level exception proving conversion, trim, film policy and initialization state remain untouched; do not generalize from the rotation test to every edit.

Specify how the viewer exits “Working…” after an error, cancellation or dropped answer, and define initialization per version, including format-3 files with multiple unset versions. Add held-job tests for preset application, manual base/trim edits, treatment changes, Undo/Reset, newer Auto, errors and version switches. **No asynchronous answer may silently replace a newer conversion choice.**

### S3-P6 — P2: the film-base picker cannot reach the border after it has been trimmed out

**Anchors:** samples confined to trim [technical plan:341](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:341); base picker requests border pixels [technical plan:448](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:448); full-scan view exists only in the separate trim tool [technical plan:464](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:464).

The normal viewer and sample function exclude the removed film border. The base tool asks the user to click that border, but the plan only restores the whole scan while the distinct trim tool is active. Switching tools cancels trimming. No defined path lets the base tool sample the hidden border while preserving the frame's trim.

**Fix:** make film-base sampling temporarily reveal the complete scan and map samples to original source coordinates without changing the saved trim. Keep ordinary black/white and Stage 2 samplers restricted to the kept picture. Restore the view on completion/Escape/switch. Test a picked border that lies entirely outside an existing trim, including every rotation. A scan with no border still needs the compatible-roll/known-base fallback from C8; revealing the full scan cannot create absent film.

### S3-P7 — P1: do not enter Rayon parallel work while holding the develop-cache lock

**Anchors:** parallel table construction [technical plan:268](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:268), develop built under the lock [technical plan:291](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:291); existing cache-lock pattern [crates/pe-engine/src/render.rs:331](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/referenced-source/crates/pe-engine/src/render.rs:331) and tile-pool scheduling [crates/pe-app/src/worker.rs:749](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/referenced-source/crates/pe-app/src/worker.rs:749). This is supplementary in-house **A1**, independently checked against those code paths.

The proposed constructor combines two individually plausible ideas: deduplicate construction under the renderer lock, and build the three tables in parallel. The tile pool deliberately runs other tile work while waiting for nested parallel work. If the lock owner enters that work and helps execute another tile that asks for the same renderer lock, it can re-enter a non-reentrant mutex and freeze. Other workers can also block on that lock. The existing tone constructor is sequential, so copying its lock pattern while adding Rayon changes the safety argument.

**Fix:** build outside renderer/cache locks and publish with a checked insertion, or use a wholly sequential construction while holding the lock. Prefer preparing plans on a worker and publishing immutable results, with bounded duplicate-build/memory behaviour. Never wait for nested pool work while retaining a renderer lock. Add a bounded small-pool, many-tile test during repeated conversion changes. This is a structural deadlock risk confirmed by source inspection; no completed Stage 3 freeze was run or claimed.

### S3-P8 — P1: the curve's extreme values can overwhelm resize filters and stored previews

**Anchors:** extrapolating curve and `T_MAX` [technical plan:238](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:238), above-white policy [technical plan:243](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:243), export/preview integration [technical plan:296](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:296); existing unclamped Lanczos filter [crates/pe-engine/src/resize.rs:1](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/referenced-source/crates/pe-engine/src/resize.rs:1). This corroborates supplementary in-house **A3** with a numerical reproduction.

With the same valid neutral conversion used in the precision probe, raw code zero produces **1,931.7235** in a single positive channel. A dust speck or opaque holder pixel can therefore become thousands of times nominal white. The working pipeline intentionally does not clamp all values before resizing; absent an active Levels/Curves clip, Lanczos combines this extreme with neighbouring pixels, including through negative filter weights.

Using the **existing `Resizer`**, a 64-pixel row at linear 0.18 with one such opaque-code spike, reduced to 32 pixels, produces **minimum −128.53285 and maximum 862.39282**. Final output clipping would turn that into a severe bright/dark artifact around the speck. This is a direct filter-level demonstration of the proposed model's input, not an observed export from an implemented Stage 3 application.

**Fix:** choose a controlled conversion toe/shoulder and an explicit finite output/headroom policy before values enter preview/export resampling. This can bound the negative-conversion model without imposing a new global clamp on Stage 2's working-space operations. Specify how the bound scales with exposure and preserves useful highlight adjustment. Test opaque-code/dust pixels inside the kept frame and along trim edges in resized outputs and stored previews, with tone neutral and active. Test the chosen limits across all conversion extremes, and retain a clear distinction between scan clipping and recoverable positive highlight headroom.

## Moderate Improvements

### S3-P5 — P2 follow-up: make the encoded-cache lifetime and budget explicit for Stage 3

**Anchors:** proposed per-display-tile cache [technical plan:137](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:137); conversion precedes tone [technical plan:279](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:279); geometry placement [technical plan:330](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:330).

The proposed key contains tile, balance and input profile. After Stage 3, Levels' encoded input also depends on conversion; output-oriented tiles depend on rotation and trim. **If every relevant change ends the drag and releases this cache before any reuse, the promised per-drag lifetime can already make that reuse safe.** The plan should show the engine/app mechanism enforcing that lifetime, rather than leaving an implied guarantee. One generation is also a lifetime bound, not a memory-byte bound. This is an integration requirement and performance follow-up, not a reproduced stale-image failure.

**Follow-up:** either cache in source coordinates or include the complete placed geometry in the identity. Include the upstream conversion/input identity, or explicitly guarantee cancellation and release before any of those inputs can change. Handle scan/opening, tile level and grey/colour layout. Charge allocations and still-held references to the existing memory budget, with a correct uncached fallback. Release/cancel safely on drag end, Escape, switch and error. The worthwhile reuse idea remains; its key or ownership lifetime must describe the actual input being reused.

Test: populate the cache, change conversion exposure/base, start another Levels drag and compare every tile with the uncached result. Repeat across rotations, trims, zoom levels, profiles and versions. Also verify that the optimization actually speeds the full five-tool workload; a Levels-only win is not sufficient evidence for the accepted Mac shortfall.

### Persist base provenance and make roll reuse deliberate

**Anchors:** stored `Conversion` [technical plan:165](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:165), transient `AutoResult::base_from` [technical plan:351](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:351), notice lifetime/folder memory [technical plan:391](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:391), preset application [technical plan:478](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:478).

`BaseFrom` appears only in the Auto result, while the estimated-base notice is meant to remain until correction. Store enough provenance with the saved conversion to preserve that state after reopening and across versions/copies. A preset drawn from an estimated result should not acquire an unjustified “measured” status merely by being copied. Define what an explicit acceptance changes.

A folder is not intrinsically a single compatible roll. Scope remembered conversion/base data to deliberately selected compatible scans or a clear roll/scanner preset; include film/treatment and channel compatibility. Validate new conversion fields in the folder-memory reader as well as edits/presets. Record an algorithm/curve version or equivalent stable recipe if future tuning could change saved appearances. These are reliability improvements, not an instruction to add a large film-stock database.

### Make border detection and defaults earn confidence on independent scenes

**Anchors:** Auto's row/column means and inward 1% margin [technical plan:365](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:365), model-generated fixture [technical plan:371](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:371), benchmark tuning [technical plan:519](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:519).

Generated negatives from the same model are useful for arithmetic, but cannot establish the model's real-film quality or border recognition. Add adversarial no-border images, clear/opaque holder margins, partial/asymmetric borders, sprocket holes, fog, saturated scenes and edge content. On uncertain detection, retain the picture or propose a reversible trim rather than confidently removing content. Define the inward margin in a way that does not silently discard a substantial strip of the actual frame.

Retain Ste's one-frame visual benchmark as the agreed personal milestone. Obtain the pair early enough to assess the model before fixing colour/default-curve decisions, and use a few additional scenes as checks against tuning to that frame alone. Compare colour-managed pixels and report alignment/crop, not just a colour-difference score on a favourable overlap.

### Reuse conversion plans independently of tone, and measure complete latency

**Anchors:** full plan build [technical plan:266](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:266), `Renderer::develop(doc)` cache [technical plan:291](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:291), conversion drag measurement [technical plan:414](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:414), cold-open goal [technical plan:47](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/2026-11-28-stage-3-negative-conversion.md:47).

Specify a `ConversionPlan` cache keyed by conversion settings, channel count and conversion matrix identity, independently of the tone document. A Levels/Curves edit must not rebuild all conversion tables. Coalesce obsolete conversion builds, keep them off the UI thread and include simultaneous old/new plans plus the encoded cache in peak memory. Test a hundred tone-only changes with an unchanged conversion and assert no conversion-table rebuild.

Measure table-build and full drag latency on the PC as well as the Mac; the laptop is the slower target and the current per-build subtarget names only the Mac. Measure cold open including reduced-level availability, Auto, plan construction and first sharp rendering. Separate initial sharp redraws and sustained coarse dragging diagnostically without redefining the existing acceptance metric. Task 1's time box and the already accepted Stage 2 exception should remain explicit; this review creates no requirement to redo the settled Stage 2 sign-off.

### Next useful step

Revise the seven correctness contracts and their tests, incorporate the already accepted in-house integration changes and specify the cache follow-up, then settle Ste's C1–C15 choices in the technical and plain versions together. Re-run the included small probes against the revised formulas/precision design. Return the amended plan for a focused check before building the conversion engine. This should be a targeted plan revision, not a repeat of the historic Stage 1/2 reviews.

## What Looks Good

- **One conversion/develop path:** screen, export, previews, histograms and samples are explicitly routed through the engine. Correct averaging semantics must still be supplied for samples.
- **Scanner channels are retained before mixing:** per-channel negative conversion belongs ahead of the matrix; conversion changes need not invalidate scanner tile data.
- **Finite-domain evaluation is useful:** exhaustive 16-bit tests can prove individual table entries without interpolation. The required correction concerns subsequent rounding/composition, not the existence of lookup tables.
- **Originals and untrusted files receive explicit protection:** read-only scan access, bounded deserialization, validity checks and planned checks against older readers are substantive safeguards.
- **Geometry is specified precisely:** half-open source-coordinate trims, every turn and pyramid level, and export/preview/histogram consistency are planned together.
- **B&W remains one-channel until toning/output:** that preserves the existing architecture and avoids unnecessary work.
- **The engine-first milestone is sensible:** correctness, real-path speed and an early user look precede the full panel. Performance targets remain measured rather than silently relaxed.

## Answers to C1–C15

These replace or refine the earlier plain-plan answers where the technical detail changes the assessment. Most notably, C2 is clarified favourably; C5 explicitly includes raw slides; C3 now favours a middle-tone contrast pivot; C10 needs a safe initialization state replacing the late-Auto exception. Product preferences here do not turn into accepted decisions until Ste chooses them.

### C1 — One Temperature/Tint pair

**Preference: Keep.** Use the existing Colour Balance panel; do not add a second Temperature/Tint pair.

**For:** One familiar set of controls reduces ambiguity and uses the existing Stage 2 behaviour.

**Against / trade-off:** Adjusting a finished positive does not necessarily resolve every conversion-related cast.

**Engineering detail:** Use conversion Shadows/Highlights balance for those specific corrections. Add another pair only if real scans establish a need.

### C2 — Linear Adobe RGB after conversion

**Preference: Conditional yes — clarified by the technical plan.** Accept linear Adobe RGB as the defined rendering space of the positive, followed by the explicit matrix into linear ProPhoto.

**For:** Task 4 now clearly places per-scanner-channel conversion before the matrix. This resolves the concern that raw measurements might merely be relabelled Adobe RGB.

**Against / trade-off:** This is a chosen rendering model, not proof that scanner dye responses produce calibrated Adobe RGB colours. A grey ramp alone cannot establish colour accuracy.

**Engineering detail:** Keep that distinction explicit; verify the model with real colour scenes and the SilverFast comparison. Define how input-profile choices behave for raw negatives. The existing classifier recognises negative RAW using negative metadata plus gamma 1.0; do not silently broaden eligibility to arbitrary gamma-encoded scans. Correct the matrix/rounding contract under S3-P1.

### C3 — Default print curve and contrast pivot

**Preference: Modify contrast; keep the curve provisional.** Prefer contrast that pivots around a chosen middle tone, with a gentle toe and controlled highlight shoulder.

**For:** A middle-tone pivot better separates contrast from exposure; a bounded shoulder also prevents opaque dust measurements from becoming enormous positive values.

**Against / trade-off:** The proposed white-anchored formula is simple and keeps its endpoints fixed, but at t=0.5 contrast −50 gives about 0.2403 and +50 about 0.009901: a 4.60-stop change in the middle. A different pivot needs a new explicit formula and reference tests.

**Engineering detail:** This refines the plain-plan answer now that the formula is available. Resolve S3-P2 and S3-P8; choose the pivot and shoulder deliberately, then check the benchmark plus other scenes. Preserve saved appearances when constants change.

### C4 — Per-channel 0.1% and 99.9% endpoints

**Preference: Modify.** Treat these percentiles as an initial Auto recipe, not a universal neutrality rule.

**For:** Percentiles resist isolated extreme pixels better than raw minima/maxima, and excluding the film border is sensible.

**Against / trade-off:** Sunsets, fog, coloured lighting and predominantly single-colour scenes may lack neutral endpoints. Independently stretching channels can change intentional colour relationships.

**Engineering detail:** Use conservative defaults; test coloured and low-contrast scenes, dust and no-border cases. Later Auto should analyse the current manual trim unless border detection is explicitly requested.

### C5 — Trim only raw scans

**Preference: Keep, including raw slides.** Accept the technical plan's scope: automatic trim for raw negatives, manual trim for raw negatives and raw positives; developed-photo cropping stays in Stage 7.

**For:** This addresses film borders without pulling the full cropping feature forward. Source-coordinate storage is appropriate.

**Against / trade-off:** A guessed border or a blanket inward margin can hide real picture content, and different trimming availability may initially be unfamiliar.

**Engineering detail:** Keep No trim and full-scan inspection. Make uncertain detection conservative and resolve the film-base access issue under S3-P6. The technical plan clarifies that raw slides are included.

### C6 — Special film skips automatic scene correction

**Preference: Keep the intent; change inheritance.** Skip scene-neutralising Auto for Souped, Redscale and Cross-processed film. Reuse a deliberately chosen compatible roll conversion, not simply the last edited frame in a folder.

**For:** This protects intentional colour effects and supports a consistent roll workflow.

**Against / trade-off:** A folder may contain mixed rolls, mixed treatments or different scan settings. Reusing whichever conversion happened to be last makes the initial result depend on browsing history.

**Engineering detail:** Distinguish base/trim measurement and basic inversion from scene alignment: align=false still performs work, so the notice should say automatic colour alignment was skipped. Keep base correction adjustable. Later ticking a treatment must not erase an existing conversion.

### C7 — Film-base, Black and White eyedroppers

**Preference: Keep, with corrected sampling and endpoint rules.** Use these three conversion tools and retain grey correction in Levels/Colour Balance.

**For:** The roles are distinct; the proposed 5×5 sample is already an improvement over a single noisy pixel.

**Against / trade-off:** The current plan hides the film border after trimming, does not separate raw and positive sampling, and promises a white result inconsistent with nonzero exposure.

**Engineering detail:** Resolve S3-P2, S3-P3 and S3-P6. Explain whether Black/White set pre-exposure endpoints or final output values; do not promise an impossible endpoint when minimum span or bounds prevent it.

### C8 — Missing-border fallback

**Preference: Modify.** Use a known compatible roll base when available; otherwise show a clearly identified estimate with a usable alternative.

**For:** Tightly cropped scans can still open as positives, and a measured base from the same setup can be valuable.

**Against / trade-off:** Scene-derived estimates can be wrong. A scan with no border cannot be corrected by asking the user to click a border that does not exist.

**Engineering detail:** Offer reuse from a compatible frame/preset or a known base value. Persist whether the base was measured, reused or estimated so reopening does not erase that information.

### C9 — Working message during initial Auto

**Preference: Keep.** Show a short working message in the viewer while keeping the application responsive.

**For:** It explains the delay and avoids flashing an orange negative.

**Against / trade-off:** A message that flickers during browsing is distracting; a failed, cancelled or discarded job could otherwise leave the viewer waiting indefinitely.

**Engineering detail:** Specify success, error, cancellation and stale-result exits. Measure cold open-to-sharp, including loading the reduced level and table construction, on both machines.

### C10 — Initial Auto as the Undo baseline

**Preference: Keep the baseline; replace the late-result exception.** Use a short initialization state in which current-photo edits wait, navigation/cancellation remain possible, and the completed initial conversion establishes the starting point. Drop stale results.

**For:** Normal Undo will not unexpectedly reveal an orange negative; the initial job cannot overwrite newer manual conversion choices.

**Against / trade-off:** Temporarily unavailable edit controls add a small delay, so failure/cancellation must have a clear exit. The original late-merge rule is more permissive but can replace newer choices.

**Engineering detail:** This aligns with the supplementary in-house B2/B3 proposal without blocking the UI thread. Carry the opening identity, requested document Arc and request generation; define the starting-point operation for every version, Discard, Undo and failure. Explicit later Auto/Detect/Reset/preset changes remain undoable.

### C11 — Auto, Reset and Off behaviour

**Preference: Modify Auto; retain the other ideas with explicit semantics.** Initial Auto starts neutral. Later Auto recalculates its analysis while retaining manual exposure, contrast and balance; Reset deliberately restores defaults while retaining base and trim.

**For:** There is a clear difference between recalculating an estimate and discarding a user's adjustments. Keeping a known base avoids repeated measurement.

**Against / trade-off:** A complete Auto reset is simpler and offers a predictable fresh start, but can unexpectedly erase careful adjustments or manual trimming.

**Engineering detail:** Make every explicit operation undoable. Detect base should change the base only; Detect trim should be explicit. Off must have defined downstream-tone and export semantics: Task 5 still applies tone, which is not an untouched raw inspection view.

### C12 — Before retains conversion and trim

**Preference: Keep.** Before should be the current converted positive with Stage 2 tone tools bypassed, with the same trim.

**For:** It supports a meaningful everyday comparison without an orange-negative distraction or changing composition.

**Against / trade-off:** It will not compare two different conversion settings, because both views retain the current conversion.

**Engineering detail:** Use Undo for a recent conversion adjustment and the clearly defined raw-view/off behaviour for negative inspection. Keep held-before and split-view semantics consistent. Include conversion and trim in BeforeCache invalidation, and test a conversion edit while split view is visible; coalesce updates so the before stream does not starve the edited view.

### C13 — Film-stock presets contain the base, never trim

**Preference: Never copy trim; make base reuse deliberate.** A roll/scanner conversion preset may include its measured base. A general film-stock starting preset should not silently impose an unrelated measurement.

**For:** Reusing a compatible roll conversion saves work and can improve consistency; excluding frame-specific trim is correct.

**Against / trade-off:** The whole conversion also includes scene-specific exposure and endpoints. A preset named for a film stock sounds more general than a snapshot from one photograph.

**Engineering detail:** Make the preset's scope and included fields clear. Preserve base provenance and validate conversion values when read from folder memory as well as edits/presets. A B&W-to-colour conversion copy must be explicitly mapped or refused rather than silently reusing meaningless channels.

### C14 — Negative thumbnails until first conversion

**Preference: Keep for Stage 3.** Leave unopened scans as negatives and update the stored preview after a conversion actually exists.

**For:** It avoids analysing every frame just to populate the strip and supports conversion once on first open.

**Against / trade-off:** A mixture of negative and positive thumbnails is harder to browse and less visually consistent.

**Engineering detail:** Mark unconverted scans clearly. Preview/cache keys must follow conversion, trim and version, and failed or cancelled initialization must not be mistaken for a completed conversion.

### C15 — Exposure ±3; contrast and balance ±100

**Preference: Keep as initial ranges.** Use these ranges initially, with useful fine control near zero and numeric entry.

**For:** They are familiar and avoid overly sensitive sliders. The technical plan now supplies concrete exposure/contrast mappings and step sizes.

**Against / trade-off:** Difficult negatives may need more than three stops, while a balance limit expressed as ±0.2 density may be too restrictive in some channels. The advertised range does not itself prove valid reachable endpoints.

**Engineering detail:** Test combined extremes and real difficult scans before fixing the limits. Clarify whether the read grids define minimum spans or quantize stored measurements, and ensure every UI/eyedropper result can be saved and reopened without a validity or precision surprise.

## Supplementary in-house review cross-check

An in-house review appeared in the live project during this review, after the initial checkout was observed clean. It is pinned as `inputs/2026-11-28-in-house-review-stage-3-plan.md`; the technical/plain plans themselves stayed unchanged. Its statements were treated as evidence to check, not instructions to execute. Relevant source excerpts were pinned in `inputs/referenced-source/`.

| Independent report item | In-house overlap / added evidence |
|---|---|
| S3-P1 | A11 identifies the matrix-ULP issue. This report adds the actual mixed-RGB and following-Levels reproduction and a concrete precision layout. |
| S3-P2 | Adds the floor-limited endpoint and exposure/White counterexamples. |
| S3-P3 | A19 flags averaging; this report quantifies it on a real code-grid patch. A2's intermediate-histogram API gap is verified against `histogram.rs`. |
| S3-P4 | B2/B3/A9 cover initialization and identity. Use the opening and requested document identity, not only a revision number. The proposed short edit-free initialization phase is acceptable if navigation and failure exits remain available. |
| S3-P5 | A8/B10/C11 cover cache identity and missing drag-end integration. This report treats a fully enforced per-drag lifetime as a valid alternative to a larger key, with byte accounting. |
| S3-P6 | B1; same missing access to the trimmed-out film border. |
| S3-P7 | A1; renderer-lock and tile-pool code inspected. |
| S3-P8 | A3; the existing resizer reproduces extreme overshoot from the proposed curve. |

**Migration deserves special care:** in-house C5/A13 is confirmed in [crates/pe-sidecar/src/migrate.rs:20](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage3-plan-review/referenced-source/crates/pe-sidecar/src/migrate.rs:20): after the format match, `read_older` currently resets every version's tone. Adding a format-3 arm alone would reset its existing tone too. Restrict that legacy tone reset to formats 1–2 and preserve the planned format-3 fixture assertions for every version. The proposed test already requires preservation; make the implementation change explicit rather than relying on the new match arm alone. Also retain the accepted explicit format-1 preset reading path and the baseline hashes captured before rendering changes.

I do **not** endorse silently discarding saved format-3 raw-negative tone edits merely because they were authored while viewing a negative. Migration should preserve user data. If a clean-tone converted starting point is preferred for those photographs, make that a reversible policy with the prior version retained or an explicit user choice. This distinguishes schema migration from a new rendering preference.

The in-house review records additional accepted integration changes, including Copy-from-previous tracking conversion edits, resize/trim comparison conditions, rescan/Keep-edits trim validity, before-cache invalidation and initialization exits. Fold them into the same revision; do not create duplicate acceptance tasks for overlapping findings. This report has checked the high-impact paths stated above, not independently rerun every assertion in that supplementary review.

## Verification record and supporting references

- Inputs were frozen with hashes; original plan files were not edited.
- `check_plan_maths.py`: **3 arithmetic checks pass**, demonstrating the specified floor/endpoint, exposure/White and sampling-order conflicts.
- Rust precision probe: **release run exits 0**, using locked offline dependencies after harness setup, demonstrating the mixed-RGB rounding/composition case and opaque-pixel resize overshoot. It uses copied accepted Stage 2 dependencies, not unfinished Stage 3 code. Its stored scalar fields and cached scanner normalization use the proposed f32 representations consistently.
- Relevant live helper files were compared byte for byte with the frozen accepted Stage 2 source. The live checkout was observed clean at `eb838daaa7559a8bd40c67d29e49db673113654c`; no project implementation files were changed. This was not a fresh audit of the entire live checkout.
- No Stage 3 implementation suite, real-film conversion comparison, Windows run or speed measurement was performed in this review.

SilverFast documents HDR/HDRi RAW's linear gamma-1.0 workflow in its [First Steps manual](https://www.silverfast.com/download/docu/silverfast9firststeps_en_2024-08-26.pdf). That supports the intended input domain, not arbitrary manually classified scans. Its [HDRi RAW description](https://www.silverfast.com/about-silverfast-why-scanning-basics-of-scanning/why-silverfast/silverfast-feature-highlights/hdr-i-raw-data-format-nondestructive-image-archiving/) also describes accompanying colour-management information. [Adobe's profile guidance](https://helpx.adobe.com/photoshop/desktop/adjust-color/color-profiles/change-a-documents-color-profile.html) distinguishes assigning and converting profiles; the clarified Task 4 proposal defines a rendered positive rather than merely assigning a tag. [Negative Lab Pro's own guide](https://www.negativelabpro.com/guide/basics/) discusses scene-neutrality assumptions and difficult colour balance; my recommendation for conservative Auto is an assessment of this plan, not a claim that another product's algorithm should be copied.
