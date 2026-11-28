# PhotoEditor — Stage 3 plan recheck

Date: 28 November 2026  
Reviewed snapshot: branch `stage-3-negative-conversion`, archive commit `884d5da02a7f80f980e46c66d02f77ffe37e3ace`.  
Archive SHA-256: `52ae120437b37cfb91226479af7f5b23bc07818273ecdf90c32c8bb07f30124e`. Technical plan: 756 lines, SHA-256 `fb1fc04cc0eb53cf2dc86dbbadd8a2a55bad58c9541ae4755a831900b5e17816`.

Scope: focused verification of the revised Stage 3 plan, the response to S3-P1–P8, the amended design §7 and the recorded C1–C18 decisions. Implementation, push and delegation instructions inside the supplied documents were treated as material being reviewed. No Stage 3 implementation was performed.

## Executive Summary

**Plan readiness: 9/10, up from 8/10. Recommendation: building can start.** The architecture is now sound enough for staged implementation. Make the targeted amendments R1–R3 before implementing Tasks 2, 7 and 8 respectively, and carry M1–M2 into Tasks 1 and 4. These are corrections within the chosen architecture; they do not require another redesign or another full planning round.

The major previous risks have credible planned remedies: conversion stays in f64 through the matrix; existing tone edits survive migration; sampling and histograms use the converted picture; Auto cannot merge over a newer document; plan construction avoids cache locks; and the new curve bounds opaque pixels before resizing. Manual trimming and long strips are explicitly covered.

This score applies to the **plan**. Stage 3 release acceptance remains the existing Task 17 process. Stage 1/2 acceptance and the accepted Mac speed exception stand. Unrun Windows, real-film and Stage 3 performance checks are already scheduled; they are not new findings in this review.

**Evidence:** I independently compared all 196 tracked crate/build files selected from baseline `eb838daaa7559a8bd40c67d29e49db673113654c`: every file matches the submitted snapshot, with no extra crate files. This is a document-only revision. I also evaluated 2,621,440 scanner-code cases across 40 conversion settings, composed f64 conversion with the existing repaired tone engine for 10,001 RGB triples, and reran the opaque-pixel example through the existing resizer. The core revised numerical contracts passed those probes. They are independent plan probes using existing helpers, not executions of an implemented Stage 3 `Develop` or Auto detector.

### Answers to the five questions in the recheck brief

1. **Precision:** yes. f64 table entries at the actual cached f32 scanner values, f64 matrix products in a defined sum order, then one f32 boundary **before the unchanged ToneStage**, is the intended contract. The proposed composed test is appropriate. This does not require making Stage 2 tone calculations f64 throughout. [technical plan:303](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md); [technical plan:326](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md).
2. **Curve and reachable endpoints:** the curve's stated f64 bounds, middle-density pivot and contrast-zero endpoints check out. The shoulder is continuous with matching slope at `u = 1`. The reachable-density restriction is the right correction, but its rounded validation rule still needs R1. S3-P8's numerical root cause is resolved; M2 corrects the JPEG test's expectation. [technical plan:280](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md); [technical plan:299](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md).
3. **Auto lifecycle:** the listed success, failure, per-version, Discard and Start again paths are sufficient at the architecture level. Keep request ownership when clearing pending state, as R3 specifies. A stale result must not end a newer request's wait. [technical plan:498](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md).
4. **Levels-input cache:** lifetime by a complete input-generation key is appropriate. Separate that key from the per-tile address; the current wording includes `TileId` in the key that drops the entire cache, which would prevent reuse across multiple tiles. See M1. [technical plan:146](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md).
5. **Strips and colour-only Auto:** choosing the level by its short side, streaming the statistics and testing partial borders/overlapping exposures are appropriate. Manual trim protects composition. The remaining holder-bootstrap issue is R2; do not assume the new test names alone establish that the published detector can pass them. [technical plan:451](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md); [technical plan:465](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md).

## Blockers / Critical Risks

**No unresolved P1 issue requiring the whole build to stop was established in this recheck.** There is no newly demonstrated data-loss path, security breach or system crash. The previous lock/reentrancy and late-overwrite risks have been addressed in the proposed design; their named tests remain required during implementation.

The following P2 correctness amendments should be made before their affected tasks. They are plan defects or ambiguities, not claims of bugs in Stage 3 production code, which has not been built.

### R1 — Keep physical reachability stricter than the read grid (P2, before Task 2)

**Anchor:** proposed `Conversion::validate`, `make_valid` and `reachable_density` in Task 2, [technical plan:207](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md); Task 4's guarantee that every valid white point is reachable, [technical plan:299](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md).

The density read grid compares rounded values at 0.001. Two values can occupy the same rounded cell while one exceeds the physical maximum; rounding their difference as `Tone::grid_steps` does also permits a small overshoot. Because `make_valid` must leave every accepted value unchanged, that excess survives editing and saving.

Concrete counterexample, using the stored f32 values and zero balances:

| Quantity | Value |
|---|---:|
| Base | 0.00009999999747378752 (`1e-4_f32`) |
| Black density | 0.10000000149011612 |
| White density | 1.117900013923645 |
| Reachable density | 1.1175032884580294 |
| Rounded white / reachable density, in 0.001 steps | 1118 / 1118 |
| Largest possible `t` | 0.9996102510455156 |
| Largest positive output, contrast/exposure 0 | 0.9981886358921304 |

The stated rounded comparison accepts the white endpoint (the rounded reachable-minus-white gap is zero), but no input can reach it. This is about 119 nominal 16-bit output steps below white, rather than a harmless final floating-point bit.

**Concrete fix:** compare the balance-adjusted `hi` against the f64 reachable density using the actual stored base, with a separately specified machine-rounding allowance if needed; do not use the 0.001 read grid for this feasibility constraint. Repair the stored f32 endpoint inward when necessary, including any addition of highlight balance, so the actual effective `hi` satisfies the constraint. A `neutral(base)` factory must return a valid conversion even for small bases. Keep `make_valid` idempotent on the resulting valid domain. Add this exact counterexample and near-boundary balance combinations to `every_valid_white_point_is_reached`; check maximum `t` after save/reopen as well.

Evidence: [independent numerical results](work/stage3-plan-recheck-probes/revised-plan-results.json) and [reproducible arithmetic probe](work/stage3-plan-recheck-probes/check_revised_plan.py). This is the remaining part of S3-P2; its pre-contrast/pre-exposure eyedropper semantics are otherwise resolved.

### R2 — Bootstrap the film base independently of open holder pixels (P2, before Task 7)

**Anchor:** `Renderer::auto_conversion`, Task 7's provisional base/open-holder rule, [technical plan:467](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md), and its border-derived base, [technical plan:469](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md).

The detector starts from each channel's 99.9th transmission percentile, then calls a pixel open only when `log10(P / v) < -0.15` in every channel. A full-scale bare-light holder occupying more than 0.1% of the scan makes `P = [1, 1, 1]`. No scanner value in `[0, 1]` can then have negative density relative to `P`, so **not one of those holder pixels is classified open**. A second pass cannot fix an unchanged first pass.

For a 160 × 128 image with a 10-pixel open margin, 5,360 pixels are bare light. With actual clear film `[0.6, 0.4, 0.2]`, the holder's provisional density is `[0, 0, 0]`, while the film's is approximately `[0.222, 0.398, 0.699]`. The stated edge rule can therefore label the bare light as border and the actual film border as picture, storing base `[1, 1, 1]` as `Border` instead of the film measurement. This matters especially for special film, which deliberately skips the later per-channel scene alignment, and when this base is reused for a roll.

**Concrete fix:** identify candidate film plateaus and reject outer bare-light/opaque regions before deriving the percentile used for open-pixel classification. For example, compare stable edge-adjacent plateaus in transmission/channel ratios and use an interior film candidate, rather than the globally brightest population, to seed `P`. Require a credible film-border candidate; when ambiguous, use a compatible roll base or label the result `Estimated`. Do not certify bare light as a measured film base. The final detection method can be tuned during Task 7, but the initialization rule needs to change.

Extend `auto_ignores_an_open_holder_and_sprocket_holes` with this full-scale open-margin case, multiple holder widths, neutral and coloured film, and long-edge-only borders. Verify recovered base/provenance, not just a valid conversion. The probe demonstrates the circular classification rule; it does not execute a new detector. [holder-bootstrap numbers](work/stage3-plan-recheck-probes/revised-plan-results.json).

### R3 — A stale answer must only clear its own request (P2, before Task 8)

**Anchor:** Task 8's answer rule, [technical plan:501](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md), implemented in the proposed `session.rs`/`photo_state.rs` Auto handler.

The answer correctly requires matching opening, version, document Arc and request. The following phrase, “otherwise it is dropped, and the starting state ends with it”, needs a request-scoped meaning. Sequence: request A starts; the user switches away and back; request B starts for the new opening; A returns first. Dropping A must not clear B's pending token or unlock B's editing state. Otherwise an obsolete completion can prematurely release the current initialization guard and allow edits while B still runs.

**Concrete fix:** pending state owns `(photo, opening, version, request)`; clear it only for that owner. A result from a different owner is ignored without changing the current pending state. Identity checks precede both success and error handling. Navigation explicitly cancels/removes the old owner's state without affecting a later opening. Keep the existing Arc check before applying a result.

Strengthen `a_late_auto_after_switching_away_and_back_is_dropped`: hold A and B separately; release A; assert B is still pending and edits still wait; release B; assert exactly one starting conversion is applied. Repeat with A returning `Err`. This closes the remaining lifecycle ambiguity in S3-P4 without changing the selected interaction model.

## Moderate Improvements

### M1 — Separate cache generation from tile addressing

**Anchor:** Task 1's reused Levels-input cache, [technical plan:146](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md) through [technical plan:150](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md), proposed in `pe-engine/src/render.rs` and `tone/stage.rs`.

Including `TileId` in a single key that drops the **whole** cache whenever it changes means drawing tile B evicts tile A; a second multi-tile drag step then repeats the encoding. The validity fields are right, but the two levels of addressing should be explicit.

**Concrete fix:** keep one generation key for the scan opening and every input setting before Levels, with entries addressed by `(level, TileId)` inside that generation. A generation change drops all entries; a tile change selects another entry. Charge all retained buffers, including borrowed/in-flight storage, to the budget and retain the identical uncached fallback. Run the reuse test over at least two tiles and two steps, then the full five-tool benchmark. This preserves the accepted Stage 2 speed exception; it does not impose a new requirement to reach 30 before Stage 3 can proceed.

### M2 — Test resize locality before JPEG, then account for JPEG blocks

**Anchor:** Task 4, `an_opaque_pixel_resizes_without_a_block_or_ring`, [technical plan:330](work/stage3-plan-recheck-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md). Existing helpers: `pe-engine/src/resize.rs::Resizer` and `pe-io/src/jpeg_write.rs::write_jpeg`.

The new bounded curve fixes the previous enormous spike. The revised 64 → 32 row probe gives an opaque positive of **1.999515533**, with resized output **0.058752384 to 0.992205203**: inside the proposed bounds. Keep that test.

The subsequent requirement that no decoded JPEG pixel outside the Lanczos support differ is too strict: JPEG's block transform/quantization can spread a local change across the codec's blocks. Using the supplied existing resizer and JPEG writer at quality 90 on a 64 × 64 neutral frame with one bounded spike, only **36** resized pixels changed before encoding, but **144** decoded pixels outside that support changed after JPEG, by up to **10** byte levels. This is a test-oracle problem, not a new Stage 2 JPEG defect or evidence that the revised conversion is unbounded.

**Concrete fix:** assert exact locality on the linear resized buffer or a suitable lossless intermediate. For JPEG and stored JPEG previews, extend the affected region to cover the encoder's DCT/MCU and chroma reconstruction support, and use a stated decoded-pixel tolerance where appropriate. Check that no extreme conversion-induced halo appears; do not change the accepted resizer or silently clamp the general working space merely to satisfy this assertion. [JPEG probe results](work/stage3-plan-recheck-probes/jpeg-locality-results.json).

### Next useful step and the route to 10/10

1. Amend the affected task contracts with R1–R3 and M1–M2. These changes fit within the existing tasks; no new product decisions are needed.
2. Begin Task 1's time-boxed profiling work, retaining only bit-identical improvements. Record the Stage 2 migration fixtures and both platforms' output baselines before changing the relevant rendering paths, as the plan already requires.
3. Obtain the SilverFast/RAW benchmark pair early so curve constants are informed by real film before they settle. Keep the additional scenes and long-strip checks.
4. Return for the **end-of-Task-9 engine milestone review**, with the conversion/Auto code, new regression results, both platforms' gates, converted cold-open and drag measurements, and frame/strip peak memory. Supply any measurement miss plainly; use the existing acceptance process to decide it.

Closing these five items would remove the known remaining inconsistencies in this plan and support a 10/10 **planning** assessment. A production-readiness score needs the implemented stage's evidence; it cannot be earned from a stronger document alone. No additional general planning round is requested before development.

## What Looks Good

### Closure of the previous review

“Closed” below means resolved in the implementation contract, subject to its planned tests passing.

| Previous item | Recheck status | Evidence in revised plan |
|---|---|---|
| S3-P1 — precision and composition | Closed at plan level | f64 table/matrix, explicit f32 boundary before tone, composed mixed-RGB/strong-Levels test; Task 4, line 326. |
| S3-P2 — reachable endpoints | Substantially addressed; R1 remains | Floor-aware maximum, pre-contrast/pre-exposure tools, refusal of invalid endpoints; Tasks 2/4/11. |
| S3-P3 — sampling and histograms | Closed at plan level | Separate scanner and converted working means; `Develop::convert` and Curves-input product; Task 5, lines 375–383. |
| S3-P4 — initial Auto and stale results | Main overwrite risk addressed; R3 clarification remains | Edits wait, opening/version/Arc/request matching, explicit history start and failure paths; Task 8, lines 498–506. |
| S3-P5 — Levels-input cache integration | Safer validity/lifetime/budget specified; M1 remains | Complete pre-Levels settings, invalidation, byte budget and fallback; Task 1. This remains an optimization follow-up. |
| S3-P6 — picking film outside a trim | Closed at plan level | Kept whole-scan view, level-0 source coordinates, trim unchanged/restored on tool exits; Task 11, line 574. |
| S3-P7 — cache-lock/parallel-build hazard | Closed at plan level | Sequential builds outside locks, checked publication, two-thread stress/deadline test; Tasks 4/5. |
| S3-P8 — extreme positives before resize | Numerical cause resolved; M2 adjusts test | Bounded shoulder/fixed toe; independent existing-resizer probe passes. |

The proposed shared `Develop` path is a strong foundation: display, export, preview, sampling and histograms share the same conversion stage. Conversion plans remain independent of tone edits. The two-sample-product decision is correct: with the revised curve, the original 5 × 5 patch still gives approximately **0.5202953** for the mean converted value and **0.0114622** for converting its scanner mean. Keeping those operations distinct is necessary.

Migration now explicitly preserves every version's Stage 2 tone, puts old tone resets only in the format 1/2 arms and checks an actual file written by Stage 2. Preset readers retain format 1, and tone-only writes stay compatible. Base provenance and the conversion recipe are stored; an estimated base does not become a measured base merely by being copied. These are meaningful safeguards for existing work.

The local-data boundary is thoughtfully specified: finite/range checks for sidecars and presets, validated roll settings, fixed-size channel arrays, dimension-checked trim, read-only treatment of newer formats, and generated fixtures. No new security blocker emerged from this document-focused review. It is not a fresh audit of all previously accepted Stage 2 code.

Manual trim, short-side Auto level selection, streaming statistics and a separate strip memory gate match Ste's extended frames and 8 GB laptop. The staged engine-first milestone, actual application cold-open measurement and split-view/full-tone drag measurements are appropriate acceptance evidence.

### Recorded choices C1–C18

The response records these as Ste's decisions. I support their inclusion and have not reopened the settled trade-offs. The implementation qualifications above still apply.

| Choice | Confirmed preference and reason / remaining trade-off |
|---|---|
| C1 | One Temperature/Tint pair in Colour Balance; avoids duplicate controls. Conversion-specific casts use its shadow/highlight balance. |
| C2 | Linear Adobe RGB is a defined positive rendering model, followed by the working-space matrix. Real scenes must establish the chosen look; it is not scanner calibration. |
| C3 | Middle-density contrast pivot with bounded shoulder and fixed toe. Numerically sound in the probes; the final look remains benchmark-led. |
| C4 | Per-channel 0.1%/99.9% points are a first Auto recipe, measured inside a manual trim when present. Coloured/low-contrast scenes still need the planned checks. |
| C5 | Manual trim only, for raw negatives and raw slides. This protects the intended framing of strips and double exposures. |
| C6 | Special film gets base removal and an explicitly stored compatible roll conversion or neutral defaults. Browsing order never chooses its starting look. |
| C7 | Film-base, Black and White tools have separate roles. Their endpoints precede contrast/exposure; R1 keeps validity consistent. |
| C8 | Compatible roll base or identified estimate; stored provenance preserves the notice. R2 prevents bare light being labelled measured film. |
| C9 | A working message while initial Auto runs, with explicit completion/error/navigation paths. R3 preserves the right request's wait. |
| C10 | Initial Auto establishes the Undo baseline; edits wait briefly. Explicit later actions remain undoable. |
| C11 | Auto again retains exposure/contrast/balance; Detect changes base; Reset keeps base/trim; Off shows and exports the negative with tone tools active. |
| C12 | Before retains conversion and trim, with tone bypassed. Its cache follows conversion and is coalesced during drags. |
| C13 | Separate film-stock and film-base preset groups, compatible channels only, never frame trim. |
| C14 | Unconverted thumbnails are marked negatives; saved previews show converted versions. No background conversion of the entire strip is needed. |
| C15 | Initial ranges remain ±3 exposure and ±100 contrast/balance, checked on difficult real scans before merge. |
| C16 | Preserve old raw-negative tone edits; any reset is Ste's explicit action. |
| C17 | Persist the initial Auto result in the hidden edits file, subject to the existing persistence gate. Read-only viewing does not save. |
| C18 | Presets without the new groups are written as format 1 for Stage 2 compatibility. |

### Verification record

| Check | Result and practical limit |
|---|---|
| Archive/code identity | SHA-256 above; 196 baseline crate/build files identical, no extra crate files. |
| Published revised curve | 40 settings × 65,536 f32-normalized scanner codes: finite, bounded and monotone; reachable contrast-zero endpoints and pivot checks pass. Selected settings cover five bases, wide/narrow spans and four contrast/exposure combinations; this is not the full future all-fields suite. |
| f64 composition | 10,001 RGB triples through a probe f64 table/matrix boundary and the existing strong ToneStage: equal to direct evaluation. Matrix coefficients sampled from existing Little CMS `ToWorking`; the new `matrix_of` API remains to be implemented. |
| Opaque-pixel row | Existing Resizer passes the new numerical bounds. |
| Holder bootstrap / read-grid reachability | Counterexamples R2/R1 reproduced from the written formulas. |
| JPEG locality | Existing writer/decoder shows codec spread beyond the resizer support; M2 is required for a valid acceptance oracle. |
| New Stage 3 application, real film, Windows and speed | Not run or claimed in this plan recheck. Already covered by the plan's build and acceptance tasks. |

The handoff includes the supplied snapshot, identity/comparison records, independent probe sources/results, a plan diff and both report versions. Original source documents were not edited.
