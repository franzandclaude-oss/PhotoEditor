# PhotoEditor — Stage 2 S2-FIN1 closure verification

**Date:** 28 November 2026  
**Reviewed archive:** `PhotoEditor-stage-2-fin1-closure.zip`  
**Archive comment:** `d41fe2f893304d95ba29b748152068a5a6c0f261`  
**SHA-256:** `274572a7ebbe807d3202162804fc9121c71e9aeb81ce3321e587a31d48ebb51a`  
**Implementation:** reported as `6435003` on `stage-2-tone-colour`; subsequent archive commits are documented as changes to documents only.  
**Scope:** the final S2-FIN1 repair and its acceptance evidence. Stage 3 and later features are outside this review.

## Executive Summary

**Score: 9/10 for Stage 2. Decision: APPROVE the reviewed snapshot for merge into `main`. S2-FIN1 is closed. No outstanding before-merge review conditions remain for this snapshot.**

Decision 197 removes decision 196's approximate power calculation throughout the tone pipeline. The two original regressions are included byte for byte and pass in normal and release profiles. The reproduced pixel now gives **[0, 0, 0]** through rendering, histogram rendering and sampled output, exactly matching the reference. The component reproduction also gives zero. The accuracy limits have not been relaxed.

I independently obtained **1,084 passed, 0 failed, 10 ignored** from the Mac workspace suite and **112 passed, 0 failed, 2 ignored** from the selected release engine checks, including both regressions, tone accuracy, golden images and real samples. All **21 sample TIFFs** passed the release test's whole-file preservation checks. All five committed golden files are unchanged; the three inherited Stage 1 fixtures also match their accepted copies.

The score remains 9 because the accepted Mac `Lots.tif` performance shortfall remains against the original target. That accepted exception does not prevent Stage 2 sign-off. Closing a correctness regression restores approval; it does not remove the recorded performance exception.

### Closure evidence

| Requirement | Verification and disposition |
|---|---|
| Remove the approximation from all affected callers | **Closed.** `tone/power.rs`, `power_lanes` and the lane-only callers are removed. `encode_f64`, `decode_f64`, `levels_f64` and `LevelsPlan::apply` use system `powf`. The render retains the earlier blocks of 64; histogram rendering uses the restored per-pixel path. |
| Preserve the original regressions | **Closed.** [crates/pe-engine/tests/review_stage2_final_precision.rs:8](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-engine/tests/review_stage2_final_precision.rs:8) and the production-pixel case at line 25 are byte-identical to the reviewer's supplied file. Both pass in both profiles. |
| Preserve the reference and earlier near-black contract | **Closed.** The complete engine directory matches the previously reviewed pre-decision-196 engine byte for byte, apart from the added regression file. The separate Levels reference, prior near-black tests and tolerances remain. The redundant reference encoding wrappers were removed as part of the rollback; their system-`powf` formula is now again the production encoding formula. |
| Retain S2-L1 | **Closed and retained.** [crates/pe-app/src/export/presets.rs:90](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-app/src/export/presets.rs:90) is unchanged from the last submission, with nonblocking open, handle-based regular-file validation and the byte cap. Its bounded FIFO regression passes. |
| Checks on the repaired Mac/PC revision | **Satisfied.** My Mac run agrees with the supplied **1,084/0/10**. The completed PC step 32 record reports **1,067/0/4**, two release precision regressions, release golden/sample checks and unchanged fixtures at `b9cf469`, documented as code-equivalent to `6435003`: [docs/superpowers/plans/2026-11-14-stage-2-results.md:785](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/docs/superpowers/plans/2026-11-14-stage-2-results.md:785). |
| Rollback performance check | **Satisfied on supplied hardware results.** PC `Lots.tif` **18.8 updates/s** against 15, `BAD.tif` **28.2**. Mac `Lots.tif` **28.6** against 30, `BAD.tif` **38.6**; the Mac exception remains accepted. The superseded 26–27 PC figures from decision 196 no longer describe this code. |
| Earlier acceptance work | **Remains settled.** S2-A1–A4, Ste's PC acceptance, the Drive round trip and Stage 1 Tasks 5/6 do not need repeating for this maths rollback. The completed-download/extracted-folder Drive workflow boundary remains as previously accepted. |

### Independent checks and limits

The supplied ZIP was pinned and safely extracted. All **312 original files** still match the ZIP after testing, and the user-supplied archive is unchanged. Dependencies were locked and offline; golden regeneration was disabled. The existing local sample corpus was explicitly enabled, so the sample test did not silently skip for lack of photographs.

The workspace total counts each Cargo target's final result once. Its raw printed pass sum is **1,085**, because a bounded child helper prints an additional result. The selected release total is **80 engine-library + 20 tone + 9 golden + 2 precision-regression + 1 sample-suite = 112**. The removed approximation had seven dedicated tests, explaining the count change from the previous submission. The separate diagnostic below adds one passing test in an isolated copy and is excluded from these totals.

Windows, live-window speed and Drive results are supplied team evidence; I did not operate the PC or independently benchmark either machine here. The archive has no Git history, so the named Git revision equivalence is taken from the supplied record. The independent byte comparison with the earlier frozen engine confirms the actual rollback contents. The latest completed PC record supersedes the earlier response's “to follow” entry.

## Blockers / Critical Risks

**None outstanding in the reviewed changes.** S2-FIN1's demonstrated image-correctness error is repaired. No new confirmed data-loss, security-breach or crash issue was found in this closure review. The earlier storage and acceptance decisions remain in force.

The original defect was demonstrated with a synthetic valid working-space pixel. The closure checks establish the repaired calculation and preservation of the real sample files; they do not suggest that those photographs were previously corrupted.

## Moderate Improvements

### Make IH-4 wait for the application to consume the save acknowledgement — non-blocking

**Anchor:** [crates/pe-app/tests/persistence.rs:1596](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-app/tests/persistence.rs:1596), `a_second_discard_after_a_late_save_changes_nothing`; helper [crates/pe-app/tests/common/mod.rs:483](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-app/tests/common/mod.rs:483), `World::idle`.

The first PC workspace run failed once at this test's final `!dirty()` assertion. The team disclosed it, then reported **20 complete persistence-suite passes** and a passing full workspace rerun. My workspace run also passes it. Unchanged code and successful reruns alone would not prove it is a test-timing issue, so I examined the synchronization.

There is a concrete timing window consistent with that assertion: [crates/pe-app/src/session.rs:1386](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-app/src/session.rs:1386) drains acknowledgements during `pump`, while [crates/pe-app/src/save_queue.rs:284](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-app/src/save_queue.rs:284) reports queue idleness independently of unconsumed acknowledgements. A writer can finish after that drain and before the test checks `idle()`. The test can then stop pumping while the photo still correctly awaits its successful acknowledgement.

Using the existing held-write hooks in a separate copy, I forced this ordering without changing production code. The queue became idle while `dirty()` remained true; a second Discard kept the same rotation; **one subsequent pump cleared dirty and the sidecar held the same rotation**. The diagnostic passes. This demonstrates the synchronization gap and a safe production outcome for that ordering, rather than independently reproducing the original Windows failure.

**Concrete follow-up:** change this test's “the save” wait to `w.idle() && !w.state().dirty()`, retaining its second-Discard, rotation and stored-state assertions. A missing acknowledgement will still time out. Avoid adding an arbitrary sleep or changing production save logic to satisfy the premature assertion. The optional diagnostic and log are included in the handoff. **This is not a new merge condition.**

### Performance and a future 10/10

The accepted exception is anchored to decision 164 in [docs/superpowers/plans/2026-11-14-stage-2-handover.md:684](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/docs/superpowers/plans/2026-11-14-stage-2-handover.md:684) and the repair's measurements in [docs/superpowers/plans/2026-11-14-stage-2-results.md:776](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/docs/superpowers/plans/2026-11-14-stage-2-results.md:776). The useful remaining performance work is to bring the Mac's difficult full-tone case reliably to **30 updates/s** while retaining the current accuracy bounds and reference images. Compare repeated runs under the same power, viewport and workload conditions. The one-run isolated-stage timing varied; the supplied record does not establish its cause.

If a faster power implementation returns in a later stage, start with the preserved channel-to-master black-point regressions and the existing near-black detail cases. Isolated ULP bounds are insufficient for subsequent clipping and strong gamma. This is future work, not a requirement to reintroduce the removed optimization or delay this merge.

### Next useful step

**Merge the reviewed Stage 2 code into `main`, retain the two precision regressions and record the resulting merge revision.** Carry the small IH-4 test-wait improvement and accepted Mac speed work into the normal follow-up list. If resolving the merge introduces functional changes, check the affected paths. No additional historical acceptance exercise is requested for this unchanged repair.

## What Looks Good

- **The repair covers the shared image pipeline.** System power is restored in [crates/pe-engine/src/tone/encode.rs:42](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-engine/src/tone/encode.rs:42), [crates/pe-engine/src/tone/levels.rs:14](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-engine/src/tone/levels.rs:14) and [crates/pe-engine/src/tone/stage.rs:237](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-fin1-closure-review/crates/pe-engine/src/tone/stage.rs:237); there is no retained approximate lane path that bypasses the repair.
- **Accuracy remains meaningfully tested.** Release Levels/Curves error is at most **3.71e-14** in the existing reference sweep; the ten-tone end-to-end sweep peaks at **5.96e-7**, within its **8.63e-6** allowance. The earlier near-black suite checks **6,748 inputs**, with worst forward error **5.58e-8**, and both new composition regressions pass.
- **The earlier safe performance work survives.** Blocks of 64 and their per-pixel equivalence test remain, while the invalid approximation is removed. The PC rollback measurement still exceeds its target.
- **File safety is preserved.** S2-L1 remains fixed, the bounded regression passes, real scan bytes are preserved and committed golden files have not been regenerated.
- **The evidence is candid and specific.** The repaired Mac/PC revisions, changed speed figures and initial intermittent test failure are recorded explicitly. There is enough evidence to approve this snapshot without reopening settled work.
