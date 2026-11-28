# PhotoEditor — Stage 2 first-milestone implementation review

**Date:** 18 November 2026  
**Reviewed snapshot:** `86e7b4ee2e28f0fd01ecac2a6fa503cf9ae628bf`; implementation identified by the brief as `fd357bc`.  
**Archive SHA-256:** `ea5046f2163c2e2ea62a84da7b402fc99dcba4727d6b80ee26236da95bd9af1b`  
**Scope:** Tasks 1–12, Levels from end to end, before Curves.

## Executive Summary

**Milestone score: 8/10. Decision: GO ON WITH CONDITIONS. Fix S2-I1 and S2-I2 before Task 13; fix S2-I3 before Stage 2 acceptance.**

The foundation is substantial and generally well implemented. The independent Mac run passes **816 tests, with 0 failures and 5 ignored**. It includes the local 21-scan preservation test, the tone precision guards, migration fixtures, redraw/failure handling and sample-lifetime tests. The three Stage 1 golden TIFFs remain byte-identical to the accepted foundation.

Three additional regressions expose gaps outside that coverage: the real window applies a completed eyedropper sample before processing Escape in the same frame; a black-eyedropper sample can miss black visibly at valid high-gamma settings; and a named-pipe destination blocks the new destination checker. All are **P2**. No new original-file deletion, security breach or crash was confirmed.

**Next useful step:** repair the two image-tool issues before building Curves on their machinery. Run the supplied regressions and affected suites, then proceed to Task 13. Keep the special-file destination fix on the Stage 2 acceptance list. The next review should include these closures and the completed Curves interaction tests.

### Verification and limits

| Evidence | Result / scope |
|---|---|
| Unmodified archive, independent macOS workspace run | **816 passed / 0 failed / 5 ignored**, exit 0; locked cached dependencies, offline |
| Real scans | The sample test passes with **21 local TIFFs**, including before/after whole-file preservation assertions |
| Golden target | **9 tests pass**; this includes regeneration/interop checks, rather than nine committed image fixtures. There are five named golden TIFF fixtures |
| Stage 1 golden integrity | All three files match the previously accepted archive byte for byte |
| Additional review regressions | **3 fail**, in a separate probe copy; baseline counts exclude these tests and their FIFO child helper |
| Escape fix experiment | The same real-window test passes after moving cancellation before sample processing in the probe copy; the production sequence was then restored |
| Windows, release, exFAT and live-user checks | Read as team evidence in the supplied brief/results; not independently repeated |

The archive and original project were not edited. All 249 archived files remain byte-identical after testing. The probe copy adds regression files and two `cfg(test)` module/alias declarations to access the actual window with a temporary test session. It does not change the sample/edit/cancellation implementations. The Escape test calls the real `eframe::App::ui` through egui/eframe's headless frame support; it is not a model of the frame order.

This is a milestone review, not final Stage 2 production sign-off. Tasks 13–20 are not implemented. The known full-tone redraw target misses remain recorded and accepted for continuing development; their disposition is addressed below.

## Blockers / Critical Risks

**No new P1 blocker is confirmed. Two correctness conditions must be satisfied before Task 13.**

The export protocol retains the important original-preservation boundary: no-replace installation, retained replacement backups, and deletion only of the export-owned temporary. Forced-copy error handling retains its source and reports its own incomplete destination. The earlier source-rename and commit-window regressions remain green.

### Stage 1 conditions — closure decisions

| Condition | Decision and supporting implementation |
|---|---|
| **S2-F1 — replace only the confirmed file** | **Close the original consent finding.** The request carries `Destination::Absent/Confirmed`; [crates/pe-engine/src/export.rs:478](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-engine/src/export.rs:478) compares it before writing, with typed re-confirmation and queued-change regressions. S2-I3 is a separate special-file hardening defect in this new checker. |
| **S2-F2 — explain failed copy recovery** | **Close.** [crates/pe-engine/src/install.rs:147](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-engine/src/install.rs:147) distinguishes no destination created, created-and-emptied, and incomplete; [crates/pe-engine/src/export.rs:722](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-engine/src/export.rs:722) maps these to the appropriate recovery message. Independent forced-copy tests pass on this Mac. The manually reported disk-image checks remain team evidence. |
| **S2-F3 — kept-backup exhaustion** | **Close.** [crates/pe-engine/src/export.rs:400](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-engine/src/export.rs:400) is explicitly advisory; the final no-replace set-aside returns `TooManyKept` at [crates/pe-engine/src/export.rs:703](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-engine/src/export.rs:703). The 1,000-backup preservation/exhaustion test passes. |
| **R6-M1 remainder — display diagnostics and bounded tile retries** | **Close.** Fallback reason is tracked separately, failure/retry tests pass, and [crates/pe-app/src/view/pacing.rs:481](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-app/src/view/pacing.rs:481) treats failures as terminal resolution while separately counting unsuccessful frames. A failed tile no longer holds the next edit indefinitely. |

### The three plan-recheck conditions

- **S2-B1-R1, forward precision:** implemented in the main tone path. [crates/pe-engine/src/tone/stage.rs:432](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-engine/src/tone/stage.rs:432) keeps balance and encoding in f64 through Levels/Curves; the independent-reference forward tests pass. S2-I2 exposes a separate precision loss when the sample is converted into a new black-point setting.
- **S2-M2-R1, terminal failed tiles:** implemented and covered by passing next-edit/release/Undo tests. Failed resolutions and successful presentations have separate counters.
- **S2-M3-R1, click-versus-drag lifetime:** post-release Levels clicks work, with context, opening, document, purpose and latest-request checks. The end-of-pump validation at [crates/pe-app/src/session.rs:1341](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-app/src/session.rs:1341) is strong. Window-level same-frame Escape ordering still needs S2-I1.

## Moderate Improvements

### S2-I1 — P2: Escape loses to a pending sample in the real window

**Location:** [crates/pe-app/src/app.rs:1147](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-app/src/app.rs:1147), `PhotoEditorApp::ui`, particularly sample application at line 1150 before `escape` at line 1151.

**Cause:** the session pump validates a reply while its tool is live, then `take_samples` immediately edits the document. Escape from that frame's input is processed afterwards. The session-level “Esc then reply” tests exercise a safer order than the window uses in this case.

**Deterministic reproduction:** open a generated scan, select the black eyedropper, hold its worker sample, then release it into the worker's completed queue without pumping. Run one real headless window frame containing Escape. The tool ends, but the sample has already edited the photo. **Observed:** red input black changes from **0 to 0.50838673**, and the document differs from its pre-click state.

**Fix:** handle cancellation before converting queued replies into edits. Prefer Escape/context invalidation before pumping/accepting sample effects, so a cancelled use is rejected at the existing identity gate. If effects can be retained after that gate, preserve enough interaction identity to revalidate them at application. Retain the text-input/dialog guards and the valid click-after-release behaviour.

**Regression:** `app::review_input_order::escape_in_the_reply_frame_cancels_the_sample_before_editing`. It fails on the supplied frame order. Moving `escape` ahead of the pump/sample processing makes this same test pass in isolation. That experiment establishes the cause; it is not a claim that a complete production fix has been merged or fully tested.

**Required before Task 13:** this test passes; the existing Esc, post-release click, late-profile/same-pump and Undo tests remain green. Include the equivalent Curves cancellation case as its tools are built.

### S2-I2 — P2: black-eyedropper rounding reintroduces the near-black precision error

**Location:** [crates/pe-engine/src/tone/stage.rs:446](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-engine/src/tone/stage.rs:446), `ToneStage::trace` stores Levels input as f32; [crates/pe-app/src/tools.rs:122](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-app/src/tools.rs:122)–the black assignment at line 132 in `levels_eyedropper`.

**Cause:** rendering deliberately encodes in f64 to protect steep black points. The eyedropper converts that precise input to f32 and stores it directly as the black point. If it rounded down, the exact rendering input is still just above the new black point; high gamma amplifies that tiny difference.

**Reproduction:** use a constant valid working-space patch with each component **0.005605392 f32**. Set the three colour-channel gammas to **9.99**, sample through the real tone trace, and apply the real black-eyedropper function. The document validates. The new black is **0.06666667**, but applying the updated stage to the chosen patch gives **0.015398715 linear**, or **0.13036923 perceptual**—roughly 33 perceptual 8-bit steps above black.

This is not the old compiled-table defect and does not contradict the passing main-path precision test. The loss occurs while constructing the next edit from the sampled value.

**Fix:** preserve sufficient sample precision through eyedropper calculations and choose a representable black boundary on the clipping side of the exact sample, subject to the documented minimum gap. A directed conversion avoids rounding the black boundary below the pixel. Apply the corresponding policy for white. This can be done without weakening the f64 rendering path or arbitrarily biasing all black-point settings by a large epsilon.

**Regression:** `black_eyedropper_really_clips_its_sample_at_high_gamma`. It calls the real trace, eyedropper and stage, with no timing hook or altered maths.

**Required before Task 13:** the chosen patch reaches the intended black result; add grey/master and colour-channel coverage, both sides of representable boundaries, and valid near-white/minimum-gap cases. Preserve the independent forward-accuracy and serialization tests. Resolve the sample precision contract before Curves inherits it.

### S2-I3 — P2: a named-pipe destination blocks its identity check

**Location:** [crates/pe-engine/src/export.rs:357](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-engine/src/export.rs:357), `destination_now`, notably line 384's directory-only rejection and line 389's identity read; [crates/pe-engine/src/source.rs:113](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/crates/pe-engine/src/source.rs:113), `stamp_at`.

**Cause:** a FIFO is neither a directory nor an ordinary regular file. It passes the new check's directory filter, then `known_stamp_at → stamp_at → File::open` opens it for reading and waits for a writer. The worker destination check never returns. The export-start identity path shares this helper.

**Reproduction on macOS:** create a throwaway FIFO named `export.tif` with no writer, then call `destination_now` against a normal loaded scan. The regression runs this in a child process, waits three seconds and kills the blocked child. **Observed:** the call does not return `Unusable`; it is still waiting inside the identity check. No source or destination file is written.

**Fix:** refuse non-regular targets, including links leading to them. Make identity acquisition nonblocking and validate the opened handle's type so a substitution between a path check and open cannot reintroduce the wait. On Unix, a nonblocking metadata-open followed by a regular-file check is an appropriate basis. Ensure the start-of-export path uses the same safe rule and preserves no-replace installation.

**Regression:** `destination_checks_refuse_a_fifo_without_waiting_for_a_writer`, Unix-only. Its child helper is intentionally ignored as a standalone test; the parent invokes and bounds it. This is a confirmed Mac case, not a claim of an independently tested Windows named-pipe defect.

**Required before Stage 2 acceptance:** the bounded test returns a clear unusable-target result, plus regular-file, directory, broken-link, source-alias and replacement-race tests remain green.

### Performance and comparison evidence

The reported full-tone misses remain material: approximately **13.4–13.6 updates/s on the laptop** against 15 for `Lots.tif`, and Mac colour cases below 30. Ste's recorded decision to continue is respected; this is not a new finding or a silent relaxation of the targets. Keep the measured shortfall and the later optimisation/usability decision visible at final Stage 2 acceptance.

The benchmark drives the same `TileView` pacing logic and worker, with bounded per-frame uploads and the real histogram, which is a useful CPU/scheduling measurement. Its `NoTextures` backend does not measure GPU upload/paint cost; the separate live-window readings and Ste's checks supply complementary evidence. I did not rerun the laptop or live-window measurements.

The Photoshop comparison in [docs/superpowers/plans/2026-11-14-stage-2-results.md](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-milestone-review/docs/superpowers/plans/2026-11-14-stage-2-results.md) is methodologically appropriate for testing Levels order: both applications receive the same perceptual working numbers via a matching profile, and both candidate orders are tested. The large mismatch for master-first versus the small mismatch for colour-first supports C6 **for Levels**. The scratch scripts/profile/output files are absent, so I could not reproduce those numbers or independently establish the claimed explanation for Photoshop's remaining rounding difference. Treat the reported result as corroboration, not proof of every Curves/profile case; preserve the comparison harness for the Curves milestone.

## What Looks Good

- **Tone is shared across the important outputs.** Screen, export, preview, histograms and samples use the common stage; tone precedes export resize, and channel-changing cases have integration coverage.
- **Identity and old-data preservation are well guarded.** Format 1/2 migration uses real old-writer fixtures and bounded readers; the three Stage 1 golden files are unchanged and existing sample preservation checks pass.
- **The steep tone path has the intended precision.** Exact encoding and f64 per-channel work address the earlier numerical condition without a growing table.
- **Delayed replies have substantial context checks.** Opening identity, held document pointers, purpose/token checks, latest-request filtering and end-of-pump validation prevent the earlier cross-photo/version cases.
- **Redraw now has a useful failure model.** Terminal failures permit progress, unsuccessful frames are not counted as successful redraws, and upload backlog is represented in the tests.
- **Clipping remains a view operation.** It is carried by tile requests and does not enter the working cache, preview, export or edits document; the integration tests remain green.
- **The Levels graph has the correct input dependency.** A Levels-only edit leaves its input histogram current; upstream changes invalidate it. The new decision-102 tests pass independently.
- **Limitations are recorded candidly.** Full-tone speed misses, deferred cache trimming and platform-specific checks are explicit rather than hidden by the passing suite.
