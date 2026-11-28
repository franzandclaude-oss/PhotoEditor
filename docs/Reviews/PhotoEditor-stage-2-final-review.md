# PhotoEditor — Stage 2 final submission review

**Date:** 28 November 2026  
**Archive:** `PhotoEditor-stage-2-final.zip`; comment `a2d3389fa375be38fdad4ab8945210f35803043e`. The brief identifies implementation `a532c53`, code-equivalent to the recorded Mac/PC test revisions.  
**SHA-256:** `f49ec7e2e22d668b81417c5da8d6d4991a6c2c87aaf6c89ac8ffe5698e3b9975`  
**Scope:** final closure evidence, S2-L1 and decision 196's new power calculation and batched callers. Later stages are outside this sign-off.

## Executive Summary

**Score: 9/10 for Stage 2. Decision: HOLD MERGE OF THIS REVISION. The previous acceptance conditions are satisfied, but new finding S2-FIN1 (P2) must close before final Stage 2 sign-off.**

The new power approximation can move a channel slightly above a following master black point. Master gamma then amplifies that tiny error into a material output error. I reproduced this with valid tone settings and a synthetic, exactly representable working-space pixel through the real render, histogram-render and sample paths, in both the normal and release profiles. The independent reference gives black; the submitted stage adds a red value of **0.00174165005 in linear light**, about **114 normalized 16-bit steps**, exceeding the **8.6295e-6** end-to-end allowance by about **202 times**.

This is a regression introduced by decision 196. Both new tests pass on the previous reviewed implementation, fail on this submission, and pass when the shared power helper falls back to the system's `powf`. No old finding is being reopened.

The existing Mac workspace suite independently passes **1,089 tests, 0 failed, 10 ignored**. Its raw printed sum is 1,090 because one child helper reports separately. In release, **117 existing engine/tone/golden/sample tests pass**; the **two additional review regressions fail**. All 21 local TIFFs pass preservation checks, and all five committed golden fixtures remain unchanged. Those successful checks are useful; their usual test inputs do not cover this new composition boundary.

### Previous merge conditions

| Condition | Disposition |
|---|---|
| **S2-L1, export-preset pipe hang** | **Closed.** [crates/pe-app/src/export/presets.rs:90](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-final-review/crates/pe-app/src/export/presets.rs:90) opens without waiting, validates regularity on the actual handle and retains the byte cap. Its adopted bounded regression and the export tests pass. The ordering lock and existing link policy remain intact. |
| **Final PC/Mac results at matching code** | **Satisfied for the submitted code on the supplied records.** The brief records PC **1,072/0/4** and Mac **1,089/0/10**, release goldens/samples and unchanged fixtures at code-equivalent revisions: [docs/Reviews/2026-11-28-stage-2-final-results-brief.md](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-final-review/docs/Reviews/2026-11-28-stage-2-final-results-brief.md). My independent Mac run agrees. I did not operate the PC or independently reconstruct the claimed Git equivalence from this archive. A repair still needs checks at its own final revision. |
| **Drive return leg** | **Closed on the supplied record.** The returned Mac folder shows gamma **1.50**, preserved other edits and originals, and appropriate backup/update behaviour: [docs/superpowers/plans/2026-11-14-stage-2-results.md:758](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-final-review/docs/superpowers/plans/2026-11-14-stage-2-results.md:758). |
| **Incomplete live-sync folder case** | **Accept as not applicable to the recorded workflow:** completed website ZIP downloads are extracted before the ordinary folders are opened; there is no desktop Drive client. This is a workflow boundary, not a universal claim that every damaged/partial archive is impossible to extract. Revisit it if live-synced folders are adopted. |
| **S2-A1 to S2-A4, Ste's PC acceptance, Stage 1 Tasks 5/6 read** | **Remain settled**, as established in the previous review. No repeat historical audit or new personal acceptance run is requested here. |

### Independent verification and limits

The original archive was pinned and safely extracted. All **306 original files** still match its bytes after review; no production file was changed in that extraction. Tests ran on macOS 26.5.1, Apple silicon, with locked offline dependencies, golden regeneration disabled and the existing 21-scan corpus.

The release check selected the engine library, `tone`, `golden`, `samples` and the added review regressions with `--no-fail-fast`, so the new failure did not prevent the remaining tests from running. The previous code comparison used the pinned `5e8ec2d` archive. The fallback was tested only in an isolated copy, then restored; the probe now contains only the additional regression file. Source and fixture hashes, counts and logs are in the handoff.

Recorded Windows, Drive and speed results remain team evidence. No independent cross-machine bit-for-bit comparison or live-window speed measurement was performed here.

## Blockers / Critical Risks

**No new confirmed P0/P1 data-loss, security-breach or crash issue was found in the reviewed changes.** The merge is nevertheless held on the P2 image-correctness regression below: it violates the agreed output-accuracy contract in the shared tone pipeline.

The review reproduction uses synthetic pixel data. The local sample test confirms the 21 original scans were preserved. This finding does not establish that any of those sample photographs was damaged.

## Moderate Improvements

### S2-FIN1 — P2: approximate channel gamma can cross the following master black point

**Locations:** the approximation in [crates/pe-engine/src/tone/power.rs:108](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-final-review/crates/pe-engine/src/tone/power.rs:108) through its exponential reconstruction at line 142; production callers [crates/pe-engine/src/tone/stage.rs:238](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-final-review/crates/pe-engine/src/tone/stage.rs:238) (`LevelsPlan::apply`) and [crates/pe-engine/src/tone/stage.rs:250](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-final-review/crates/pe-engine/src/tone/stage.rs:250) (`apply_lanes`); the public scalar helper [crates/pe-engine/src/tone/levels.rs:15](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-final-review/crates/pe-engine/src/tone/levels.rs:15).

**Cause:** `power` can be one or more f64 steps above `powf`, as its own allowed error acknowledges. A value exactly on the next Levels black point under the independent definition can become a tiny positive value after subtraction and clamping. Master gamma **9.99** then raises that tiny positive input to approximately its one-tenth power. The isolated power's small relative error therefore does not bound the composed image error.

The affected contract is explicit in [docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:520](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-final-review/docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md:520): the per-channel Levels/Curves result must be within **1e-6** of its independent reference, and the final linear output within **half a 16-bit step plus 1e-6**. Both are exceeded by the new tests.

**Concrete render reproduction:** start with `Tone::default()` and set only:

```rust
tone.levels.red.gamma = 2.0;
tone.levels.master.in_black = 1615.0_f32 / 8192.0; // 0.1971435546875
tone.levels.master.gamma = 9.99;
let linear = (201875.0_f64 / 67108864.0) as f32;
let pixel = [linear; 3];
```

`Tone::validate()` succeeds. The input is **0.0030081719160079956**, inside the encoding curve's linear segment, so the new encoding approximation is not needed to produce this failure. The reference red-channel square root is exactly the selected master black point.

| Value | Submitted calculation | Independent reference |
|---|---:|---:|
| Red after its own gamma | 0.197143554687500028 | 0.1971435546875 |
| Final linear RGB | **[0.00174165005, 0, 0]** | **[0, 0, 0]** |

`ToneStage::apply`, `apply_with_curves_input` and `trace` reproduce the error. Their agreement confirms that the shared calculation is affected. The full output difference is about 114 linear 16-bit steps, rather than a harmless isolated f64 rounding difference. I have not claimed a matching real photograph or a screen screenshot; the generated working pixel exercises the actual production stage.

The companion component test feeds perceptual **63/64**, red gamma **0.5**, master black **(63/64)²** and master gamma **9.99**. `levels_curves` gives **0.03580556764** where `reference_levels_curves` gives **0**, also violating the 1e-6 component bound.

**Evidence:** [review_stage2_final_precision.rs](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/outputs/stage-2-final-review-handoff/regressions/crates/pe-engine/tests/review_stage2_final_precision.rs) contains both regressions. They fail on the submitted implementation in normal and release profiles. The same two tests pass on the pre-decision-196 implementation. Keeping the independent references unchanged and routing the shared power helper through `powf` makes both pass again, with all rendered/sample values back at zero.

**Concrete repair options:**

1. **For a narrow final-sign-off change, remove decision 196's approximation or restore system `powf` for the affected shared calculations**, retaining the S2-L1 repair and earlier accepted speed work. The handoff's candidate fallback preserves the scalar/batched interfaces and replaces the approximate kernel with `powf`.
2. If retaining the fast approximation, add an exact/reference-quality fallback wherever its error can be amplified by following Levels/clipping operations, and validate the complete composition. Correcting only the public helper leaves the private scalar/batched production callers affected. A blanket snap-to-black must not break the earlier S2-B1-R1 near-black detail cases.

**Isolated repair result:** **118 release tests pass, 0 fail, 2 ignored**: the two new regressions plus **116 existing library/tone/golden checks**. This identifies a working correctness fallback; it is not a Windows or performance certification of a final production patch. The release sample suite passed on the submitted code; it was not rerun in the fallback experiment.

**Before-merge closure:** keep both regressions, verify the chosen repair through scalar, batched, histogram and sample paths, retain the existing independent-reference/near-black tests and unchanged golden fixtures, then run the normal required Mac/PC gates and release golden/sample checks at the repair revision. Expand the composition cases if keeping an approximation. Do not change the reference or relax the output tolerance to accept the demonstrated error.

### Performance and the 10/10 target

The recorded laptop gain from decision 196 is useful: `Lots.tif` **26–27 updates/s**, against 15. The Mac's drag is essentially unchanged at about **29 against 30**, with faster histograms and a slightly slower isolated stage. These are the recorded side-by-side results, not new measurements by this reviewer: [docs/superpowers/plans/2026-11-14-stage-2-results.md:729](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-final-review/docs/superpowers/plans/2026-11-14-stage-2-results.md:729).

The accepted Mac performance exception remains explicit; it is not raised again as a new defect. Image accuracy must be restored before retaining an optimization for sign-off. Any rollback/fallback needs its own relevant performance check, and its results should replace the approximation's figures. The current evidence does not justify 10/10 against the original targets.

### Next useful step

Make one focused repair for **S2-FIN1**, or omit the new power optimization from Stage 2. Return the two passing regressions and the required checks for that pinned repair revision. The previous file-safety, PC acceptance and Drive conditions stay closed unless the repair changes those paths. No additional historical review is needed.

## What Looks Good

- **S2-L1 is properly fixed.** The reader checks its opened handle and cannot wait on the demonstrated Unix FIFO; the existing ordering design is preserved.
- **The remaining acceptance evidence is now specific.** The final Mac/PC records identify matching code; the Drive return verifies the expected gamma and preservation behaviour. The older bookkeeping items are settled.
- **The scalar and batched paths remain coherent.** Block/histogram equivalence tests cover channel layouts and block boundaries. The shared screen/export tone path remains in place.
- **Independent references remain useful.** The new `encode_by_powf`, `decode_by_powf` and separate Levels definition let the approximation be checked against the established formula. The new regression demonstrates why composed boundary cases belong alongside the isolated power tests.
- **The optimization can be isolated.** The fallback removes the demonstrated error without undoing the preset repair, storage safeguards or earlier tone-stage work. The original scans and committed reference fixtures remain intact.
