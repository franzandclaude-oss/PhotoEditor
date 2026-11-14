# PhotoEditor — round 5 response verification

**Date:** 13 November 2026  
**Reviewed code:** `42a7f5bd893579c8f2fbcc8be2f6f1aaee655c77`, frozen from the supplied local project.  
**Baseline:** round 5 snapshot `e2d902d`.  
**Response reviewed:** [docs/Reviews/2026-11-13-response-to-round-5-review.md](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/docs/Reviews/2026-11-13-response-to-round-5-review.md).

## Executive Summary

**Updated score: 8/10 for the reviewed headless foundation. Decision: GO to viewer implementation, with explicit limits on later acceptance and user testing.**

The response is supported by the code and by an independent Mac test run. **R5-M1 and R5-M2 are closed. R5-M3 remains open**, as the response acknowledges. The Windows Task 1b result is now recorded as passing, so the earlier requirement to obtain that recorded result has been satisfied. I did not independently rerun the Windows hardware check or query live CI.

This is permission from the architecture review to proceed with Task 13b, not a finished-product release approval or unconditional stage-1 sign-off. Complete IH-9 before connecting the real window-close lifecycle. Complete R5-M3 and IH-14 before user testing with externally supplied edits files. Retain the remaining stage-1 dispositions and sample checks.

**Next useful step:** start the viewer's coordinate/tile work, and make IH-9 a prerequisite for wiring window close. In parallel, agree the sidecar metadata budget so R5-M3 and IH-14 have concrete acceptance criteria.

### Evidence checked

| Independent check | Result |
|---|---|
| Unmodified current workspace suite on macOS/aarch64 | **344 passed, 0 failed, 2 ignored** |
| Original engine/application review files | Supplied test contents retained byte-for-byte, with team tests appended |
| Focused round-5 engine/application tests | **10 passed**, including the original reproductions |
| Original sidecar regression, restored to the review copy | **Fails**, reproducing the outstanding allocation problem |
| IH-1 to IH-6 added persistence regressions | Pass within the full workspace run; related changed paths inspected |
| Windows display gate | Passing result documented; not independently rerun |
| Windows suite and latest CI | Team-reported; not independently verified live |
| Real sample scans | Not rerun in this verification |

Tests used the locked dependencies offline. The original suite was run before restoring the outstanding sidecar test. That explains why “344 green” and “one known failing sidecar regression” are both true. No production source was changed in the original project or the frozen review copy.

## Blockers / Critical Risks

**No additional unresolved P0/P1 issue was confirmed in this follow-up.** The in-house review did identify two material edit-loss scenarios, IH-1 and IH-2, that my original independent pass missed. They should not be dismissed as minor improvements. I have now checked their fixes and passing regressions:

- **IH-1:** [crates/pe-app/src/session.rs:1248](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-app/src/session.rs:1248), `load_did_not_land`, now distinguishes changes still owned by the open photo from the only copy held separately. A cancelled or failed retry no longer clears that held-only copy. The regression covers cancellation and failure.
- **IH-2:** [crates/pe-app/src/photo_state.rs:879](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-app/src/photo_state.rs:879), `discard_unsaved`, together with `take_back` and `own_snapshot_returned`, keeps a reclaimed, unwritten snapshot dirty rather than presenting it as saved. The regression checks that it can subsequently reach disk.

The additional IH-3 to IH-6 changes address the reported discard/reload/close sequences, and their regressions pass. This verification checked the current code and tests; it did not independently replay every in-house test on each pre-fix commit.

**IH-9 remains a lifecycle condition for the viewer.** [crates/pe-app/src/save_queue.rs:328](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-app/src/save_queue.rs:328) requests shutdown without joining the writer. In `writer_loop`, shutdown can exit with delayed retries outstanding, and `writer.write` at line 376 has no unwind-to-failure boundary. The response already records these limitations. No production input causing a writer panic was demonstrated here, and the ordinary session close gate currently protects queued work. Before the real window owns shutdown, test a pending retry, an active write, a panicking writer and cancellation of close. Define which work must finish and which failure must remain visible; merely catching a panic does not prove shutdown preserves ownership.

## Moderate Improvements

### Status of the independent findings

| Finding | Status | Verification |
|---|---|---|
| R5-M1: shared RGB tone curve | **Closed** | Channel-specific curves used for forward/inverse reduction; original and added 8/16-bit odd-edge checks pass |
| R5-M2: fallback used only during opening | **Closed** | Effective profile shared by loading/rendering/rebuild/preview paths; fallback, unchanged stored choice, no opening write and export-gate tests pass |
| R5-M3: ZIP metadata allocated before entry limit | **Open, P2** | Original regression still fails with the same allocation |

**R5-M1 implementation:** [crates/pe-engine/src/linearize.rs:96](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-engine/src/linearize.rs:96) measures each channel independently; [crates/pe-engine/src/pyramid.rs:217](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-engine/src/pyramid.rs:217) selects that channel's forward and inverse curve. The unequal-curve reproduction now yields approximately **[0.500004, 0.499991, 0.499996]**, against a reference near [0.5, 0.5, 0.5]; previously its blue component was 0.430073. The equal-curve control also passes. This closes the demonstrated matrix/TRC defect; it does not remove the explicitly accepted LUT-profile approximation.

**R5-M2 implementation:** [crates/pe-engine/src/input_profile.rs:87](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-engine/src/input_profile.rs:87), `resolve_effective_input_profile`, centralizes the stored-choice-to-Auto fallback. [crates/pe-engine/src/render.rs:183](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-engine/src/render.rs:183), `effective_input_profile`, supplies the same profile to subsequent draws. Session rebuilds and save previews use that renderer result, and [crates/pe-app/src/session.rs:675](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-app/src/session.rs:675) supplies the explanatory banner. The original document is retained. Both channel transitions draw, and choosing a usable profile removes the fallback.

**R5-M3 evidence:** [crates/pe-sidecar/src/store.rs:175](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-sidecar/src/store.rs:175) and its preview path at line 291 still construct the ZIP archive before checking the application limit. The restored test again measured **43,200,144 bytes in one allocation** before rejecting a **30,377,980-byte** archive with **300,001 empty entries**. This is the largest individual allocation, not peak memory or a reproduced crash.

The proposed ZIP preflight is a reasonable direction, but end-of-directory fields are untrusted. Validate ZIP64, contradictory count/size/offset fields and actual raw directory records, including duplicate names. A small declared count alone must not bypass the budget. Apply a shared protected reader to main/backup reads, previews and save preflight.

**Keep IH-14 paired with R5-M3.** [crates/pe-sidecar/src/format.rs:79](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-sidecar/src/format.rs:79) still deserializes complete profile/version lists before later validation. A container budget alone will not bound those JSON allocations. Limit collection counts while reading, define an aggregate metadata budget, and add a fixed historical format-1 fixture with a custom profile. These remain acceptance work; this verification has not added a new independent allocation measurement for IH-14.

### Discard semantics must carry through to the viewer

The new rule is coherent: Discard returns to the latest snapshot already entrusted to autosave, or the last saved state if there is no pending snapshot. The changed paths in [crates/pe-app/src/photo_state.rs:879](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-app/src/photo_state.rs:879) and [crates/pe-app/src/session.rs:824](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/crates/pe-app/src/session.rs:824) now agree with the leave gate. Cancelled close also keeps held changes until actual `CloseNow`.

This has a user-visible consequence, candidly recorded in the response: after the autosave delay, Discard does not undo the already submitted change, including a Keep edits / Start again decision. Viewer wording must reflect that behaviour and preserve access to the appropriate undo/recovery actions. Do not present it as a general return to the state at opening.

### Windows gate and remaining acceptance

The current [docs/superpowers/plans/2026-11-11-stage-1-results.md:193](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round5-response/PhotoEditor/docs/superpowers/plans/2026-11-11-stage-1-results.md:193) records the Windows Vulkan `Bgra8Unorm` check: 62,080 captured pixels, no differences. I accept this as the team's recorded gate evidence, rather than continuing to list it as missing. It is not an independent measurement on this review machine, nor proof for every future display/backend.

The team should confirm the latest Windows/macOS CI run at the commit used to start the viewer. Rerun the real-scan checks for stage acceptance; they were not rerun for this response. The score increase reflects the verified fixes and stronger regression coverage, while the known resource limits and unbuilt product components still constrain readiness.

## What Looks Good

- The response clearly separates fixed findings from deferred work; it does not claim R5-M3 is solved.
- The original reproductions are retained unchanged. Added coverage exercises both sample depths, odd image edges, opposite scan-channel transitions and preservation of stored edits.
- The fallback is a rendering policy with a visible notice, not a silent rewrite of the user's saved profile.
- The saving fixes address ownership as a whole: queued snapshots, held failures, carried reload edits and cancellation now have explicit state and targeted regressions.
- The Windows display evidence fills the specific recorded gate that was missing from the review snapshot.

The engineering direction is sound. Proceed with the viewer under the acceptance conditions above.
