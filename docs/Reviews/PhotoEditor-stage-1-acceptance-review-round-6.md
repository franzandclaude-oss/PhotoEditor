# PhotoEditor — Stage 1 acceptance review, round 6

**Date:** 14 November 2026  
**Reviewed snapshot:** `c359791cffbe973bbb545da4376ff5b83e391817`, branch stage-1-foundation; code through `dbe5dc0`.  
**Archive SHA-256:** `a89bacbdeae6b3f039d8abd33ca5b1eb3e9d4d25d1dd82149c5c842275e033f5`

## Executive Summary

**Stage 1 decision: NOT YET. Score: 7/10 for Stage 1 acceptance readiness.**

Stage 1 is substantially implemented and its existing automated evidence is strong. However, a new independent reproduction demonstrates that export can replace the actual original scan after it has been renamed while open. **R6-B1 is a P1 data-loss risk and must be closed before Stage 1 sign-off.** Two further P2 findings concern display-profile recovery and the performance readout.

The previous **R5-M3 and IH-14 can now be closed** for the reviewed acceptance criteria. Their original allocation regression and new collection limits pass. IH-9's writer shutdown/panic work is also present with passing regressions. These closures stand independently of the new export finding.

This review expands the previous 8/10 headless-foundation scope to the completed viewer, window lifecycle, thumbnails, export and acceptance instrumentation. The new score reflects a newly demonstrated risk in that broader scope; it does not retract the earlier verified fixes.

**Next useful step:** Billy should make a small acceptance-fix milestone, beginning with R6-B1 and the supplied failing test. Verify source preservation on both platforms, then return the fixed commit for a focused sign-off check. Prefer closing both P2s in that milestone too; their permitted timing is stated below.

### Scope and independent evidence

Reviewed the supplied archive, changes since `42a7f5b`, the acceptance brief, recorded Mac/PC results and relevant design gates. The application is a Rust desktop workspace using egui/eframe/wgpu, LittleCMS, custom TIFF I/O and local ZIP sidecars. The relevant security boundaries are local file parsing and file replacement.

| Check independently run on macOS/aarch64 | Result |
|---|---|
| Original current workspace suite, before adding new review tests | **496 passed, 0 failed, 2 ignored** |
| Real scan checks using the locally available sample folder | **21 scans passed; all remained byte-for-byte unchanged** |
| Three committed golden renders | All passed, **largest sample difference 0** |
| Original R5-M3 allocation reproduction | Pass; largest allocation before rejection **65,557 bytes** |
| IH-14 collection-limit allocation test | Pass |
| Manually run ignored colour precision measurement | Pass; recorded near-black limits retained |
| New round-6 regressions | **3 failures**, reproducing the three findings below |

The real-scan test exercises expected structure/classification/notices, tile rendering, a 512-pixel 16-bit TIFF export/readback and whole-file preservation. It is more than a file-open smoke test. It does not establish pixel-perfect full-image rendering for every scan.

Commands used locked cached dependencies offline. The sample/golden rerun used the optimized development test profile, **not release mode**; the team's separate release results remain recorded evidence. Windows performance, display/hardware checks, cyanoneg execution and the final live window interaction checks were not rerun on this review machine. The existing CI/OneDrive limitations and accepted profile-hash limit remain as recorded; they are not new findings.

The briefs and project documents were treated as evidence and scope context. No production code, original project files or real samples were changed.

## Blockers / Critical Risks

### R6-B1 — P1: export protects the old pathname instead of the loaded original file

**Location:** [crates/pe-engine/src/export.rs:302](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:302) and line 345, `export_hooked`; [crates/pe-engine/src/export.rs:354](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6/PhotoEditor-stage-1-foundation/crates/pe-engine/src/export.rs:354), `refuse_the_scan`; Windows `hold_scan` at line 363. The loaded identity is already available through [crates/pe-engine/src/scan.rs:64](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6/PhotoEditor-stage-1-foundation/crates/pe-engine/src/scan.rs:64), `Scan::source`.

**Cause:** both safety checks compare the destination with whatever file currently occupies `scan.path`. They do not compare it with the identity of the source that was loaded. If that original has been renamed and a replacement occupies its old path, the checks protect the replacement. The Windows hold is also opened through the old path when export starts, so it does not repair that identity mistake. The reproduced failure occurs before either export safety check, without a narrowly timed race.

**Reproduction, implemented in the supplied engine test:**

1. Open/load `scan.tif` into the renderer.
2. Rename that original to `renamed-original.tif` using the filesystem.
3. Write a different scan at the old `scan.tif` path.
4. Export the still-open photo to `renamed-original.tif`.

**Observed on this Mac:** export returns `Ok(())`. The replacement at the old path remains intact, but the actual loaded original has been replaced by the export. The test compares bytes before/after and fails. The ordinary overwrite/link tests do not cover a moved original whose old name now identifies another file.

**Impact:** loss of the original TIFF container and metadata, violating the fundamental source-preservation guarantee. This is a sign-off blocker even though normal-path exports and all existing tests pass. The sequence was reproduced on macOS; Windows must be tested rather than inferred from the shared implementation.

**Concrete fix:** anchor export to the loaded source identity, not a fresh interpretation of its pathname. Before starting and before committing, verify that the current source still matches `scan.source`; refuse with a recoverable source-changed error if it does not. Also compare any existing destination against the loaded identity, including aliases. Retaining an appropriate source handle can strengthen this contract. Required identity/handle checks must fail safely when unavailable instead of silently permitting replacement.

**Acceptance before Stage 1 sign-off:** `export_keeps_the_loaded_original_safe_after_it_is_renamed` passes unchanged; add the renamed-source/old-path-missing case and repeat on Windows. Exercise replacements before export and before commit, plus existing hard-link, symlink/directory-alias, cancellation and ordinary successful-export cases. In every refusal the original source and pre-existing destination bytes must survive, with no orphaned temporary file.

## Moderate Improvements

### R6-M1 — P2: a parseable but unusable screen profile prevents rendering

**Location:** [crates/pe-app/src/display_profile.rs:21](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6/PhotoEditor-stage-1-foundation/crates/pe-app/src/display_profile.rs:21), `read_display_profile`; [crates/pe-app/src/worker.rs:1145](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6/PhotoEditor-stage-1-foundation/crates/pe-app/src/worker.rs:1145), `render_tile`.

**Cause:** profile reading falls back to sRGB only when the ICC bytes cannot be parsed. Parsing does not establish that the profile supports the renderer's RGB display output. A valid greyscale ICC profile is accepted as the screen profile, then the actual tile transform refuses it.

**Reproduction:** provide the committed Gray Gamma 2.2 ICC bytes through `ProfileSource::Bytes`, open an ordinary RGB scan, and draw a tile using the returned display profile. The supplied application test fails with `Color(Mismatch("a colour image needs an RGB profile"))`.

**Impact:** a misconfigured/unusable system profile can leave every requested tile failing instead of recovering through sRGB. The worker discards the error with `.ok()`; the viewer still considers the tile missing, so subsequent repaint requests can repeatedly schedule the same failing work. Tile failure is directly reproduced; sustained CPU usage was not separately measured.

**Concrete fix:** validate the actual working-space-to-RGB display conversion on the worker when accepting a screen profile. Fall back to sRGB when it cannot be constructed. Surface a useful diagnostic and avoid indefinitely retrying a deterministic tile failure without a state/profile change.

**Acceptance:** `display_profile_falls_back_when_parsed_profile_cannot_draw_rgb_tiles` passes; retain valid RGB-monitor profiles and cover a parseable profile with an unusable transform. Confirm switching to a valid monitor/profile restores rendering.

**Timing:** preferably before Stage 1 acceptance; if explicitly carried into early Stage 2, close it before wider display/hardware user testing. It is not evidence that the already checked Mac/PC monitor profiles were wrong.

### R6-M2 — P2: the longest-frame-gap readout hides long stalls

**Location:** [crates/pe-app/src/debug.rs:126](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6/PhotoEditor-stage-1-foundation/crates/pe-app/src/debug.rs:126), `FrameRate::longest_gap`; its recent-frame filter at line 116.

**Cause:** `tick` retains the frame immediately before the one-second window, but `longest_gap` filters it out before pairing consecutive timestamps. Any stall whose preceding frame has aged out is omitted.

**Reproduction:** record one frame at time 0 and another 1,500 ms later. Read the longest gap on the second frame. The supplied test gets **0 ms**, where the gap that just ended is **1,500 ms**. No real sleep is used.

**Impact:** the Stage 1 debug instrument can display reassuring “longest gap” figures while excluding a serious hitch. This does **not** prove that the laptop actually stalled or invalidate the separately counted frame rate, open-to-sharp timer, export timings or memory measurements. It does limit what the recorded gap numbers establish about smoothness.

**Concrete fix:** measure consecutive frame pairs before discarding the predecessor of the time window; include a pair when its ending frame lies in the window. Keep the per-second frame count's separate semantics.

**Acceptance:** `frame_gap_readout_reports_a_stall_longer_than_its_one_second_window` passes; add a boundary-straddling gap and an aged-out gap. Repeat the laptop pan/zoom and export-while-panning observation with the corrected readout.

**Timing:** can be an explicit early-Stage-2 measurement condition after R6-B1 closes. Do not present the old readout as proof that no long stalls occurred.

### Verification of previous conditions

| Item | Decision and basis |
|---|---|
| R5-M3 | **Closed.** [crates/pe-sidecar/src/container.rs:61](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/container.rs:61) validates bounded end records and actual directory records before ZIP indexing. Both normal reads and preview reads use the protected path. Count/size/offset checks, ZIP64, duplicates and long metadata have targeted coverage. The original 43,200,144-byte allocation reproduction now rejects after a largest allocation of 65,557 bytes. |
| IH-14 | **Closed.** [crates/pe-sidecar/src/format.rs:121](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/format.rs:121) bounds profiles/versions/supersedes while reading, without trusting a size hint; duplicate profiles are rejected. A fixed historical format-1 custom-profile fixture and migration test are present and pass. The measured rejected-input allocations remain bounded by the JSON read buffer, rather than an unbounded list expansion. |
| IH-9 | **Closed for the reported shutdown/panic cases.** [crates/pe-app/src/save_queue.rs:357](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/round6/PhotoEditor-stage-1-foundation/crates/pe-app/src/save_queue.rs:357) waits with a bound; retries remain owned until serviced, and writer panics become failures. Active-write, retry, panic and never-returning-writer regressions pass. This does not promise durability after an OS crash or forced termination. |
| Other round-5 small items | Fixes/dispositions are present: frozen reload discard, autosave completion checkpoint, source stamps and changed-source errors, notice wording, test tolerances and the recorded hash/measurement decisions. No re-report of the explicitly accepted hash limitation. |

### Engineer handoff and next check

The handoff contains two new standalone test targets, one per crate, plus evidence logs. Copy them to the matching `crates/pe-engine/tests/review_round6.rs` and `crates/pe-app/tests/review_round6.rs` locations. They reuse existing test helpers and need no new dependencies.

~~~sh
cargo test -p pe-app -p pe-engine --test review_round6 --locked --no-fail-fast -- --nocapture --test-threads=1
~~~

Expected at this snapshot: **three failures, exit code 101**. After fixes: all pass, followed by the relevant existing suites and platform checks.

**Minimum return-for-sign-off package:** the R6-B1 fix, its regressions passing on both platforms, relevant export/source-preservation checks and an explicit disposition/date for each P2. Prefer fixing all three together. Then a focused verification can decide acceptance without reopening resolved findings or rerunning unrelated work.

## What Looks Good

- **The earlier sidecar boundary work is substantive.** Container checks now precede ZIP allocation, JSON lists are bounded during parsing, and historical format compatibility has a fixed fixture. These address the actual failure mechanisms.
- **Existing export correctness has useful independent evidence.** All three golden renders match exactly; all 21 real samples load, render a tile, export/read back and retain their original bytes. The new P1 is a missing identity scenario rather than a general failure of the output pipeline.
- **TIFF writing and parallel conversion have meaningful coverage.** Strip ordering, metadata, bit depths, row batching and dither coordinates are exercised, including equivalence to one-row-at-a-time output.
- **Memory ownership remains deliberate.** Exports share level zero; JPEG's whole-image allocation is granted first. Pixel-buffer ownership and tile limits have targeted tests. The additional export working memory and untrimmed thumbnail disk cache are already disclosed.
- **The save/close model has real recovery coverage.** Held saves, reloads, delayed acknowledgements, cancellation of close and panicking writers are tested through the actual session and writer components.
- **The viewer mathematics has concrete checks.** Physical-pixel positioning, shared tile edges/gutters, zoom about the pointer and fitted placement are covered. The accepted UI layout and cache-pruning follow-ups do not need to be promoted into blockers.

The project is close to Stage 1 acceptance. Preserve the demonstrated progress, fix the source-identity defect, and return the concrete evidence above for sign-off.
