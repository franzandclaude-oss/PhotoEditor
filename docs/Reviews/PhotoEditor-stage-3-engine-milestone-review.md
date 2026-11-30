# PhotoEditor — Stage 3 engine milestone review

**Date:** 30 November 2026  
**Snapshot:** `d896f5c418d4785839224cbf5b8458eeff1ee97c`, branch `stage-3-negative-conversion`.  
**Archive SHA-256:** `1b8928dd43a80750a66d3da66a51fda8dc51d69493e16f635f49a05437cc6b42`.  
**Scope:** implemented Tasks 1–9, the previous review's remaining items, the milestone evidence and the six questions in the new brief. Tasks 10–17 remain future work. Instructions embedded in the supplied documents were reviewed as project material, not executed as commands to implement, push or merge.

## Executive Summary

**Engine milestone score: 9/10. Recommendation: Task 10 can start, with two functional fixes carried into that work before the panel is accepted.** The conversion engine, shared rendering path, file migration and initial Auto lifecycle are in good shape. I found no critical source-data loss, security breach or crash requiring the whole build to stop.

The two fixes are **S3-ENG-1: an explicit Auto request on special film still skips alignment**, and **S3-ENG-2: reusing an estimated roll base erases its estimated status**. Both are reproduced through real `Session` actions/loads in an isolated copy. They affect the Auto and roll-setting controls that Task 10 will expose. They do not require an architectural restart.

I independently ran the unchanged submission: **1,282 passed, 0 failed, 14 ignored** across the workspace. A targeted release run of the numerical, Auto, develop, trim, Stage 2 output-baseline and golden tests gave **96 passed, 0 failed, 3 ignored**. The five existing golden files are byte-identical to the previous accepted snapshot. The private `samples/` directory was absent from those suite runs; I separately ran a read-only diagnostic on the available real 35 mm RAW sample.

The supplied Mac/laptop measurements and Ste's four-part milestone checks support proceeding. I did not independently rerun Windows or the performance bench and have not converted their recorded results into claims of fresh measurements. One performance-evidence qualification matters: the generated files called “64 Bit HDRi RAW” contain RGB only, with no infrared page. They test the conversion at the stated dimensions, but do not establish the full HDRi strip loading/memory case. See S3-ENG-M2.

**On Mac speed:** retain the 30/s target and report the upload ceiling alongside it. I recommend accepting the recorded 28.6–29.0/s tone-heavy case for this milestone, with an explicit Stage 3 exception for Ste to accept; do not silently generalize the Stage 2 exception or redefine every future target as “whatever the ceiling is”. Raising the eight-upload limit is not necessary to start Task 10.

This is an engine-milestone recommendation, not final Stage 3 release sign-off. Stage 1/2 acceptance stands. Real-film benchmark quality, the panel, trim tool, preset integration and final acceptance remain the already-planned later tasks.

## Blockers / Critical Risks

**No P1 blocker was established.** The two P2 findings below should be fixed before accepting the Task 10 panel and its commands. Panel construction can proceed while these small command/provenance corrections are made.

### S3-ENG-1 — Explicit Auto remains disabled for special-film alignment (P2)

**Location:** `Session::auto_housekeeping`, [crates/pe-app/src/session.rs:2765](work/stage3-engine-milestone-review/crates/pe-app/src/session.rs); `convert::finish`, [crates/pe-engine/src/convert/auto.rs:2170](work/stage3-engine-milestone-review/crates/pe-engine/src/convert/auto.rs). Expected behaviour: [Task 10: explicit Auto on special film](work/stage3-engine-milestone-review/docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md).

Every Auto job gets `align: !doc.film.colour_intended()`, regardless of mode. That is correct for **initial opening** of Souped, Redscale or Cross-processed film. It is incorrect for `AutoMode::Again`: the agreed panel contract says that pressing Auto is an explicit request to align even special film. The engine receives `align = false` and rebuilds neutral endpoints instead of analysing the scene endpoints.

**Reproduction:** open the same generated negative with each of the three special-film flags, then send `Action::AutoAgain`. All three remain at black `[0.1, 0.1, 0.1]`, white `[2, 2, 2]`. The aligned control for the same generated pixels is:

| Endpoint | Aligned control |
|---|---|
| Black | `[0.028860116, 0.03393829, 0.039609957]` |
| White | `[1.2439779, 1.504047, 2.1845732]` |

This is not a request to change the protective behaviour on opening or when a tick is added later. It is the distinction between an automatic initial conversion and the user's explicit Auto command.

**Concrete fix:** derive alignment from the mode: `Start` follows `!colour_intended()`, `Again` enables alignment, and `DetectBase` keeps its base-only meaning. Preserve the current exposure, contrast, balances and on/off state, as `finish` already does for Again. Keep the resulting change one Undo step. Add a session regression for each flag and a combined-flags case; confirm opening still skips alignment, explicit Auto calculates the endpoints, and Undo restores the previous conversion.

Evidence: `review_probe_explicit_auto_aligns_special_film` in the handoff, with all three flag cases printed in [application probe log](evidence/application-probes.log). The existing 29 `opening_raw` tests pass but do not cover this distinction.

### S3-ENG-2 — Roll reuse removes the estimate warning (P2)

**Locations:** `Session::auto_housekeeping` passes only the base numbers, [crates/pe-app/src/session.rs:2746](work/stage3-engine-milestone-review/crates/pe-app/src/session.rs); `convert::measure` assigns `BaseFrom::Roll` on fallback, [crates/pe-engine/src/convert/auto.rs:2090](work/stage3-engine-milestone-review/crates/pe-engine/src/convert/auto.rs); `starting_conversion` overwrites the source for a whole special-film roll setting, [crates/pe-app/src/session.rs:854](work/stage3-engine-milestone-review/crates/pe-app/src/session.rs). The badge depends solely on `BaseFrom::Estimated`, [crates/pe-app/src/notices.rs:83](work/stage3-engine-milestone-review/crates/pe-app/src/notices.rs).

A valid `RollSetting` can contain a conversion whose base was estimated. Reopening another scan with that setting turns the source into `Roll` and removes the estimate badge, although no measurement or user film-base pick occurred. Both the ordinary no-border fallback and the whole-conversion special-film path lose that information.

**Reproduction:** seed folder memory with `Conversion::neutral(BASE, BaseFrom::Estimated)`, open a borderless negative and wait for Auto. Normal and Souped cases both report `reused=Roll`, `badge=[]`. The numerical base is reused, but the confidence information has been lost. This contradicts the agreed principle that copying an estimate does not turn it into a measured base; preserving it only through presets will not cover roll reuse.

**Concrete fix:** carry the source/confidence along with the roll's base, rather than transporting just `[f32; 3]`. Preserve `Estimated` when the stored roll source is estimated in both the fallback and whole-conversion paths. If the interface needs to show both facts, display “roll setting — estimated base” or separate reuse origin from measurement confidence. Ensure reopening and saving preserve the warning. Do not try to reconstruct the source from an already flattened `Roll` value.

Add session tests for estimated normal-film fallback and estimated special-film roll reuse, a measured-base control, and save/reopen. The tests must check the badge as well as the numeric base. This should be corrected before Task 10's *Use for this roll* makes the workflow routine.

Evidence: two failing contract probes in [application probe log](evidence/application-probes.log). These are additional review probes, not failures in the submitted suite.

## Moderate Improvements

### S3-ENG-M1 — Keep Decision 209's ambiguity visible when a base is reused

**Locations:** side agreement establishes credibility at [crates/pe-engine/src/convert/auto.rs:1872](work/stage3-engine-milestone-review/crates/pe-engine/src/convert/auto.rs), and the result becomes `Border` at [crates/pe-engine/src/convert/auto.rs:2078](work/stage3-engine-milestone-review/crates/pe-engine/src/convert/auto.rs). Decision 209 is explicitly disclosed in [docs/superpowers/plans/2026-11-28-stage-3-handover.md:52](work/stage3-engine-milestone-review/docs/superpowers/plans/2026-11-28-stage-3-handover.md); it is not an undiscovered implementation defect.

The physical ambiguity is real: without a visible rebate, a flat unclipped bare-light margin can resemble a film border. I accept using a heuristic candidate to provide a starting picture. I do not regard side agreement alone as a guarantee that the candidate is unexposed film.

An independent generated case with no rebate, bare light 0.99 and actual film base `[0.6, 0.4, 0.2]` returns approximately `[0.9900206, 0.9900053, 0.9900053]` labelled `Border`. This is the declared gap. Per-channel alignment can largely cancel the wrong base when endpoints are recomputed from the same image; special-film neutral conversion, Detect base and roll reuse do not have that protection.

**Recommendation before the roll UI is finalized:** retain whether the candidate came only from side agreement. Use an estimated/inferred confidence indication for that path, while keeping its numerical starting result. Reusing it must preserve the uncertainty; a manual film-base pick or stronger evidence can establish a measured base. The simplest conservative implementation can reuse `Estimated`; a richer distinction must follow the project's saved-format compatibility rules. Keep regression coverage of the ambiguous case with its expected confidence, rather than deleting it because its pixels are indistinguishable from a supported case. No detector can manufacture information absent from the scan.

This is a bounded image-quality/provenance limitation, not raw-file damage or a reason to stop all development. [independent ambiguity probe](evidence/auto-and-hdri-probes.log).

### S3-ENG-M2 — The generated HDRi performance fixtures omit infrared

**Locations:** `make_raw` labels the files as HDRi, [crates/pe-app/examples/make_raw.rs:1](work/stage3-engine-milestone-review/crates/pe-app/examples/make_raw.rs); `negative::Header` writes a single RGB/grey IFD, [crates/pe-testkit/src/negative.rs:715](work/stage3-engine-milestone-review/crates/pe-testkit/src/negative.rs) and [crates/pe-testkit/src/negative.rs:778](work/stage3-engine-milestone-review/crates/pe-testkit/src/negative.rs). The real scan loader retains infrared at full size, [crates/pe-engine/src/scan.rs:60](work/stage3-engine-milestone-review/crates/pe-engine/src/scan.rs).

The generated colour files contain three 16-bit channels: **48-bit RGB raw, not a full RGB-plus-infrared HDRi workload**. Loading the generated fixture through the real loader gives `infrared=false`; the real 35 mm sample gives `infrared=true`. The 545 MB generated 120 strip omits about **181.5 MB** of uncompressed full-resolution infrared samples; the 35 mm strip omits about **174 MB**. These additional bytes matter to file loading and peak memory even though conversion uses RGB only.

**Concrete fix:** keep the current results, labelled accurately. Extend the performance fixture with a realistic full-size 16-bit infrared page recognized by the loader, and assert that `scan.ir` exists and has matching dimensions. Before final Stage 3 performance acceptance, repeat cold open and peak-memory measurements for the frame and both strips with that fixture. The current figures have substantial apparent headroom, so this is not a reason to stop Task 10; it is a limit on what the current performance evidence proves. Do not estimate the missing peak and call it measured.

Evidence: [generated-file channel probe](evidence/auto-and-hdri-probes.log), [real-file diagnostic](evidence/thin-border-trace.log). The performance runs and Ste's checks themselves are reported in [Task 9 results](work/stage3-engine-milestone-review/docs/superpowers/plans/2026-11-28-stage-3-results.md); I have not claimed fresh Windows measurements.

### Answers to the six questions in the brief

**1. What should “30 a second on the Mac” mean?** Keep 30/s as the target, with refresh rate, visible tile count, actual drawn level and coarser fraction recorded. At 60 Hz, the eight-upload rule gives a fully recomputed 9–16-tile view a ceiling of `60 / ceil(tiles/8) = 30/s`. An activity-window rate near 30 and the five-second rate of 29.8 can describe the same cadence; print both rather than selecting the more flattering denominator. The recorded tone-heavy 35 mm case at 28.6–29.0 is a small, disclosed miss. I recommend accepting it at this milestone and recording an explicit Stage 3 exception for Ste's acceptance. The Stage 2 exception is relevant context, not automatic acceptance of every future drag. Do not raise the upload limit without measuring frame smoothness, or replace the target globally with “at the ceiling” — a later larger tile count must not silently lower the requirement. The strip results also show that some runs remain below their 60/s ceiling. [docs/superpowers/plans/2026-11-28-stage-3-results.md:170](work/stage3-engine-milestone-review/docs/superpowers/plans/2026-11-28-stage-3-results.md); [crates/pe-app/examples/redraw_bench.rs:512](work/stage3-engine-milestone-review/crates/pe-app/examples/redraw_bench.rs).

**2. Is Decision 209 acceptable?** Acceptable as a disclosed inference for an initial picture within this milestone, with the confidence/reuse qualification in M1. Requiring perfect detection of two physically indistinguishable inputs is not workable. Labelling every inferred candidate as a measured border and allowing that apparent certainty to propagate to a roll is avoidable. Keep the ambiguous input in regression coverage. This is my review judgement, not a claim that Ste already accepted this departure.

**3. Is the 30-second no-progress guard strong enough?** Yes, for the deadlock it is intended to catch. The test still completes 50 steps × 64 tiles and checks 50 plan builds. Each step waits for its tiles before the next begins, so one stuck tile cannot be hidden indefinitely by progress in future steps; after the remaining tiles finish, the quiet timer fires. The change separates the former laptop runtime failure from a freeze and retains the completion assertions. A process panic also fails through channel disconnection. It is a liveness test, not a speed benchmark. [crates/pe-engine/tests/develop.rs:395](work/stage3-engine-milestone-review/crates/pe-engine/tests/develop.rs); [crates/pe-engine/tests/develop.rs:435](work/stage3-engine-milestone-review/crates/pe-engine/tests/develop.rs).

**4. Is the thin-border rule right for Ste's 35 mm sample?** I measured this case independently. At Auto level 1 (2285 × 1509), the top candidate spans **nine lines** and **10,287 sampled pixels**. It passes `flat`, `border_shaped` and `border_like`. It is rejected because only that side agrees and it has no additional evidence: `agreed=[1]`, `evidence=false`, `credible=false`. Thus this sample is **not rejected by the minimum-width or minimum-sample checks**. The returned base is approximately `[0.23334, 0.10680, 0.04796]`, `Estimated`. This confirms the detail in the handover's Task 7 notes and corrects the speculation in the milestone brief/results note. Do not lower size thresholds to address it. Keeping the conservative one-side policy is reasonable; use Task 11's explicit base pick or a compatible measured roll base when only one edge is available. If a less conservative one-side Auto mode is wanted, specify its confidence separately. [crates/pe-engine/src/convert/auto.rs:1872](work/stage3-engine-milestone-review/crates/pe-engine/src/convert/auto.rs); [read-only real-scan trace](evidence/thin-border-trace.log).

**5. Is the laptop speed acceptable?** On the submitted evidence, yes for continuing: the lowest reported 18.8/s exceeds the 15/s target, and the reported restarted-machine generated-frame open is 0.82 s against 6 s. The latter has the RGB-only workload qualification in M2. A plan-build median near 3.8 ms, with three maxima over 10 ms in 36 drags, does not itself establish a user-visible failure; the plan's explicit under-10-ms build target was on the Mac, while the PC was to be measured. Keep maxima and end-to-end edit latency visible. Do not compare laptop and Mac rates without noting that the laptop often draws a coarser level. Current results do not justify more speculative optimization before the panel. [laptop results](work/stage3-engine-milestone-review/docs/superpowers/plans/2026-11-28-stage-3-results.md); [reported first open from disk](work/stage3-engine-milestone-review/docs/superpowers/plans/2026-11-28-stage-3-results.md).

**6. What about decision 201 and hand-marked RAW?** Keep the explicit manual override and the strict automatic negative classifier. For the notice, distinguish “not recognized as linear RAW” from “not marked negative”. I would suppress the non-linear-data warning for an already recognized SilverFast linear RAW case (`Gamma=1` with the existing HDR/raw evidence), even if `Negative=No`; that flag concerns the interpretation the user has overridden. Do not use a generic gamma field alone to broaden automatic negative classification. Implement a separate linearity-notice predicate rather than weakening `has_raw_negative_markers`. This is a small notice refinement for the later panel, not a milestone blocker. [crates/pe-engine/src/classify.rs:11](work/stage3-engine-milestone-review/crates/pe-engine/src/classify.rs); [crates/pe-engine/src/classify.rs:32](work/stage3-engine-milestone-review/crates/pe-engine/src/classify.rs); [crates/pe-engine/src/input_profile.rs:63](work/stage3-engine-milestone-review/crates/pe-engine/src/input_profile.rs).

### Next useful step

Start Task 10 with S3-ENG-1 and S3-ENG-2 as explicit acceptance tests for its Auto and roll controls. Decide how the inferred-base confidence from M1 is shown and saved before completing *Use for this roll*. Preserve the current engine architecture and the accepted time box on Stage 2 speed work.

Carry M2 into the performance evidence before final acceptance. The next integrated review should cover the panel, conversion eyedroppers, manual trim, presets and before/after as Tasks 10–14 are completed. In particular, Task 11 must use `sample_both` for scanner samples, and Task 14 must preserve conversion in the before document. Those are already scheduled future work, not new milestone defects.

## What Looks Good

The implemented `Develop` path puts scanner-channel conversion before colour mixing and rounds once to f32 before the unchanged tone stage. The table entries use the actual f32-normalized scanner grid. Display, export, preview, histogram and sampling share this path. The strong-Levels composition, exhaustive channel checks and release tests provide meaningful evidence rather than just testing a grey ramp.

The cached scanner tiles survive conversion edits, and tone edits reuse conversion plans. Plan construction uses single-flight slots, sequential building and waits outside cache locks; panic cleanup releases a failed slot. The two-thread 3,200-tile test exercises the integration. The new `sample_both` correctly separates the mean scanner sample from the mean of converted working pixels. [crates/pe-engine/src/render.rs:602](work/stage3-engine-milestone-review/crates/pe-engine/src/render.rs); [crates/pe-engine/src/render.rs:863](work/stage3-engine-milestone-review/crates/pe-engine/src/render.rs).

The Auto lifecycle now has request ownership across opening/version/document/mode; stale success and error answers do not clear a newer wait. Edits and export are gated during initialization, failed rebuilds have a separate unconverted state, and read-only/unconfirmed scans respect persistence rules. Initial conversion preserves existing tone edits and establishes the history baseline. These are substantial improvements over the original plan. [crates/pe-app/src/session.rs:2809](work/stage3-engine-milestone-review/crates/pe-app/src/session.rs).

Migration keeps Stage 2 tone in every format-3 version; newer recipes are identified before a full parse, avoiding a mistaken corrupt-file/backup fallback. New conversion fields have finite/range checks, trim is dimension checked, roll input is bounded and validated, and the original scan remains outside edits-file writes. I found no new security blocker in these changed paths. The existing source/file-safety acceptance is not being reopened.

The trim geometry consistently maps display, export, preview, histogram and samples through `Placed`, including turns and reduced-level inward rounding. Replacement-scan trims are fitted across versions/history. Without a trim, existing output baselines remain unchanged. The dust/resize tests now distinguish linear filter bounds from JPEG effects; their broader Lanczos undershoot bound is justified and does not clamp the general working space.

### Previous recheck items

| Item | Milestone verdict |
|---|---|
| R1 — reachable white vs read grid | Resolved: `effective_ends` is shared with rendering; reach has a separate 1e-12 cross-platform allowance rather than a 0.001 grid overshoot. The old counterexample is refused. `neutral(base)` repairs small bases. |
| R2 — holder/base bootstrap | Original clipped-holder circular initialization is corrected by plateau analysis. Decision 209's unclipped/no-rebate ambiguity remains disclosed; M1 records my judgement on its confidence. |
| R3 — stale result clearing a new wait | Resolved in request ownership; stale answers change nothing before success/error handling. |
| M1 — Levels-input cache generation | Superseded by Ste's decision 199 to stop after measurement and retain no optimization. No unused cache implementation needs approving. |
| M2 — JPEG locality | Addressed: linear/lossless locality and codec-aware preview/export tests. Legitimate Lanczos undershoot is bounded explicitly. |
| S3-P1/P3/P7/P8 | Precision/composition, two sampling products, safe plan construction and bounded conversion are implemented and exercised. |

### Verification record

| Evidence | Result / limitation |
|---|---|
| Unchanged submission, workspace | 1,282 passed / 0 failed / 14 ignored; offline locked dependencies. No private samples directory in this suite. |
| Unchanged submission, selected release engine tests | 96 passed / 0 failed / 3 ignored across seven targets. |
| Existing image baselines | Five golden files unchanged. All 306 label/hash records in the Mac/Windows Stage 2 baseline tables agree; platform comment headers differ. Baseline check passes in dev and release. |
| Additional session contract probes | Three fail as expected to demonstrate ENG-1 and the two ENG-2 routes. Their output is separate from the submitted passing suite. |
| Additional engine probes | Reproduce the explicitly known Decision 209 source label and the missing IR page in the generated fixture. |
| Real 35 mm scan | Read-only loader/Auto diagnostic passes; confirms real IR page and the one-side credibility rejection. Photo and sidecar were not changed; photo is excluded from the handoff. |
| Mac/Windows performance and Ste's milestone checks | Reviewed as supplied evidence; no fresh independent timing or Windows run is claimed. |
| Snapshot integrity | All 360 extracted input files remain unchanged. Review modifications are isolated in a separate probe checkout. |

The engineer handoff contains both reports, the pinned submission and external brief, test logs, input hashes and reproducible probe sources/patch. It contains no copy of Ste's private sample photograph.
