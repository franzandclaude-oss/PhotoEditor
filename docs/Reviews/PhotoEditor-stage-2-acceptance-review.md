# PhotoEditor — Stage 2 acceptance review

**Date:** 25 November 2026  
**Update:** Includes the subsequently supplied Mac stage review and independent reproduction of its C-1 finding (S2-A4 below). This revision replaces the initial three-item merge checklist.  
**Snapshot:** `f21502d7d599232d675e4f66cf5c4e6e5e00ab2a`; the brief identifies implementation `bbcb435`, with later commits limited to documents.  
**Archive:** `PhotoEditor-stage-2-acceptance.zip`  
**SHA-256:** `cd51afbf40372dd479c07987b4338cd2d5770fc335edd9a05b6b2ea8183fbab9`  
**Scope:** Completed Stage 2, with detailed review of changes since the Levels milestone. Rust 2024 desktop application: egui/eframe, worker pools, tiled processing, Little CMS and local files. The load target is large local scans and interactive editing; server traffic/authentication assumptions do not apply.

## Executive Summary

**Score: 8/10. Decision: ACCEPT WITH CONDITIONS — fix S2-A1, S2-A2, S2-A3 and S2-A4 before merging Stage 2. Sign-off remains conditional until those fixes are verified.**

Stage 2's image-editing implementation is strong. Curves, the colour panels, before-and-after, presets and the interaction tests substantially complete the planned stage. All three milestone findings **S2-I1, S2-I2 and S2-I3 can be closed**.

The independent Mac workspace run passes **1,010 tests, with 0 failures and 8 ignored**. The real-scan test ran against all **21 local TIFFs**, including whole-file preservation checks. The three accepted Stage 1 golden TIFFs remain byte-identical. Four additional review regressions fail: failure cleanup can truncate a different file substituted at a temporary pathname (**P1**); a preset file substituted after inventory can block reading indefinitely (**P2**); the Curves black eyedropper can exceed the claimed 16-bit precision bound (**P2**); and a typed curve value can land on a different point (**P2**, Mac C-1). The two settings issues require concurrent changes in the Presets folder; ordinary, undisturbed saves and listings pass.

The score stays at 8 because the original-file protection promise must hold on failure paths too. These are focused file-handling, sample-precision and point-field identity repairs, with reproductions and concrete fixes below. The known redraw shortfall is already explicitly accepted by Ste for this stage; it is not a new acceptance blocker.

**Next useful step:** Billy fixes S2-A1, S2-A2, S2-A3 and S2-A4, runs the supplied regressions and affected preset/Curves suites, then the workspace/required project gates on Mac and Windows. Use the included Mac review, add the PC stage review, check their findings, and return the four closures for verification before Ste's merge decision.

### Verification and limits

| Check | Independent result |
|---|---|
| Unmodified snapshot, locked dependencies, offline Mac workspace run | **1,010 passed / 0 failed / 8 ignored**, exit 0 |
| Local samples | All **21 TIFFs** covered by `every_sample_opens_and_is_left_untouched`, including toned exports and before/after source hashes |
| Golden target | **9 tests pass**. There are **five committed golden TIFF fixtures**; the nine also include protection/interop tests |
| Frozen golden integrity | All three Stage 1 TIFFs match the accepted foundation; all five current fixtures match the Levels milestone |
| Milestone regressions | Original Escape, black-eyedropper precision and FIFO-destination regressions pass; Curves Escape/release equivalents also pass |
| New review checks, isolated probe | **4 fail**, plus one intentionally ignored FIFO child helper invoked by its bounded parent |
| Isolated repair experiments | Retained-handle cleanup preserves the test TIFF; nonblocking, no-follow open with handle-type validation makes the FIFO test pass. The 31 existing settings integration tests also pass with the experimental repairs |

The eight baseline ignored entries comprise five manual measurements/disk checks and three pipe-test child helpers; those helpers are exercised by their parent tests. I independently ran the normal Mac workspace suite, not the Windows suite, release suite, live-window benchmarks, Photoshop or physical/exFAT disk checks. Those remain supplied team evidence. The Mac review was supplied after the initial report and is assessed below. The PC stage review has not been assessed here.

The archive was refreshed during review with four documentation-only changes (initial snapshot `0a773f0` → `f21502d`); every implementation file is identical. The updated brief explicitly identifies the Curves precision assumption assessed in S2-A3. The local extraction now matches all **279 files** of the pinned refreshed archive. No implementation file was changed in that extraction. Review regressions ran in a separate copy, using generated fixtures and temporary directories. No original photograph was altered by the review. The FIFO test adds only a test-only scheduling hook between the real inventory and the real reader. The truncation test uses the project's existing `save_preset_hooked` interface; it changes no save implementation. Experimental repairs were then removed from the probe. The Mac C-1 check adds a test-only module using the existing real-window harness. Its point/channel widget-ID experiment prevents cross-point application in that check; the intended commit/cancel behaviour still needs production validation. The handoff contains tests and evidence, not a production fix patch.

### Milestone closure decisions

| Finding | Decision and evidence |
|---|---|
| **S2-I1 — Escape before replies** | **Close.** [crates/pe-app/src/app.rs:1499](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/app.rs:1499) handles Escape before the pump and sample application. Curves also ends a released press before pumping. The original actual-window regression and Curves same-frame Escape/release tests pass. |
| **S2-I2 — eyedropper precision** | **Close.** [crates/pe-app/src/tools.rs:129](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/tools.rs:129) uses `levels_in_exact` with directed clipping conversion. Black/white tests cover both rounding directions, colour/grey scans, gamma extremes and gap constraints; the original high-gamma reproduction passes. |
| **S2-I3 — export special files** | **Close for the export checker.** [crates/pe-engine/src/source.rs:116](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-engine/src/source.rs:116) opens nonblocking on Unix and checks the opened handle; [crates/pe-engine/src/export.rs:392](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-engine/src/export.rs:392) and the start path reject non-regular targets. The original FIFO and added start-of-export checks pass. S2-A2 is a separate reader in the new preset subsystem. |

The four Stage 1 conditions closed at the milestone remain closed. Nothing in the new findings reopens the engine's no-replace export/confirmed-destination protocol.

## Blockers / Critical Risks

### S2-A1 — P1: failed preset-save cleanup can empty another file

**Location:** [crates/pe-app/src/settings_presets.rs:648](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/settings_presets.rs:648), `save_inner` drops its original handle; [crates/pe-app/src/settings_presets.rs:659](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/settings_presets.rs:659), `empty_temp` reopens the temporary pathname for writing and calls `set_len(0)`. Both move failure and copy fallback reach this cleanup.

**Cause:** a random name and `create_new` establish ownership when the temporary is created. They do not establish that a later open of that pathname reaches the same file. Another writer with access to the Presets folder can rename the temporary and put a link at its old name. A subsequent failed install reopens that link and truncates its target. No-replace installation protects the destination but does not protect this cleanup.

**Deterministic reproduction on macOS:**

1. Create a generated 8 × 8 TIFF outside a temporary Presets folder and start a normal preset save.
2. At the existing `between` hook, after writing/syncing the temporary, rename that temporary to a retained filename and put a symbolic link to the TIFF at the former temporary name.
3. Put another preset at the requested destination, forcing the real no-replace move to fail.
4. The save returns an error and preserves the competing destination, but cleanup follows the substituted link. **The TIFF shrinks from 332 bytes to 0.**

**Impact:** irreversible loss of a different user-writable file, potentially an original scan, during a failed settings save. This is a concurrent pathname-substitution case requiring write access to the Presets folder, not a claim that every ordinary save damages photographs. It violates the application's explicit original-preservation boundary.

**Concrete fix:** retain the operation-owned file handle through install/fallback and truncate only through that retained handle if cleanup is required. Never reacquire write ownership by reopening the temporary pathname. For copy fallback, read from the owned source handle (rewound appropriately), or otherwise establish handle ownership without a new check/open race. Preserve the no-replace destination rule and the no-new-delete policy. Checking metadata or adding only `O_NOFOLLOW` is insufficient: a substituted ordinary file/hard link is also not the operation's temporary.

**Regression:** `failed_preset_install_never_empties_a_file_substituted_at_its_temp_path` in `crates/pe-app/tests/review_stage2_acceptance.rs`. It fails against the supplied implementation. Retaining the original handle and using it for cleanup makes it pass in the isolated experiment: **332 → 332 bytes**.

**Close before merge when:** the regression passes, successful saves/name clashes/forced-copy success and failure still behave correctly, and handle lifetime/rename behaviour is verified on Windows too. The experiment validates the cleanup cause; it does not certify a complete, cross-platform production patch.

## Moderate Improvements

### S2-A2 — P2: preset listing can block after its regular-file check

**Location:** [crates/pe-app/src/settings_presets.rs:337](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/settings_presets.rs:337), `list_presets` checks directory entries by name; [crates/pe-app/src/settings_presets.rs:367](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/settings_presets.rs:367), `read_preset_file` subsequently uses blocking `File::open` without validating the opened handle.

**Cause:** inventory and reading are separate operations. A regular `.json` file can become a FIFO between them. Opening it for reading waits for a writer before the 64 KB limit or JSON validation can take effect. Static pipes and links are correctly skipped by inventory; that does not cover a substitution after inventory.

**Reproduction on macOS:** begin with a valid regular preset. After the real listing has inventoried and sorted it, a test-only hook renames it aside and creates a FIFO at the same pathname. Continue the real reader with no FIFO writer. **The call is still blocked after three seconds; the parent kills the isolated child.** No file content is mocked.

**Impact:** the preset list never completes, retaining a background job. Session refreshes coalesce behind the outstanding list token in [crates/pe-app/src/session/presets.rs:94](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/session/presets.rs:94), so repeatedly reopening the menu does not recover the listing. Saving also consults `list_presets`. This is a confirmed Unix/Mac availability defect, not an independently verified Windows pipe case or a claim that the UI thread itself blocks.

**Concrete fix:** open preset inputs without waiting, refuse links according to the preset policy, and check regularity on the actual opened handle before reading its bounded contents. On Unix, `O_NONBLOCK | O_NOFOLLOW` plus handle metadata is an appropriate basis. Preserve the 64 KB and bounded-curve checks. Share the safe-open mechanism with other readers where appropriate, while retaining their different link policies; the export checker already handles this class of risk.

**Regression:** `settings_presets::review_acceptance::listing_does_not_wait_if_an_inventoried_file_becomes_a_pipe`. The child helper is intentionally ignored when run alone and is bounded by its parent. The nonblocking/handle-validated isolated experiment makes it pass immediately.

**Close before merge when:** the bounded regression passes and the existing preset parsing, save/list, symlink, size and name checks remain green. This reader should be hardened before accepting the settings subsystem.

### S2-A3 — P2: Curves' sampled black point exceeds the claimed precision bound

**Location:** [crates/pe-engine/src/tone/stage.rs:509](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-engine/src/tone/stage.rs:509), `ToneStage::pixel` rounds the Curves input to f32 for `ToneTrace`; [crates/pe-app/src/tools.rs:302](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/tools.rs:302), `curves_eyedropper` takes that nearest-rounded sample and `black_point` stores it directly.

**Cause:** rendering evaluates the curve at the f64 input, while the new endpoint is set from a rounded f32 sample. When that sample rounds down, the pixel lies just above the endpoint. The channel curve's slope and the master curve's slope multiply; bounding either alone does not establish a sub-16-bit error for the composition.

**Concrete reproduction:** a constant valid linear working patch `[0.2568_f32; 3]`; master points `(0,0), (1,255), (255,255)` on the editor's 0–255 scale; each colour curve initially `(0,0), (140,255)`. All initial points are on the editor's grid, and the chosen black point has room before the white point, so the minimum-gap rule is not forcing a compromise. Pick Black through the actual trace/eyedropper, validate the new tone, then apply the actual stage.

**Observed:** sampled input/new black **0.54375666**, but output is **0.00011194057 linear**, or **0.00144627218 perceptual**, instead of black. That is about **7.3 linear 16-bit steps**, or **94.8 perceptual 16-bit steps** (about **0.37 of an 8-bit step**). It is much smaller than the old Levels high-gamma failure, but it disproves the refreshed brief's “far under a 16-bit step” assumption and exceeds a 16-bit clipping tolerance.

**Concrete fix:** carry the exact Curves input through sampling, after balance and Levels, and round black endpoints towards clipping and white endpoints in the opposite direction. Compute that precise input consistently even when sampling will enable a previously identity/inactive Curves stage. Keep the existing point spacing, point-count and validity rules, and the f64 renderer. Reuse the Levels directed-conversion mechanism where possible.

**Regression:** `curves_black_eyedropper_clips_its_sample_with_a_steep_master` in `crates/pe-app/tests/review_stage2_acceptance.rs`. It fails on the supplied code with no altered engine or tool maths.

**Close before merge when:** the reproduced sample clips correctly, with companion white/grey-scan and both-rounding-direction cases, including active Levels/balance and a previously identity Curves stage. This is a new Curves finding; the Levels S2-I2 fix remains closed.

### S2-A4 — P2: a typed value commits to another curve point (Mac C-1)

**Location:** [crates/pe-app/src/panels/curves.rs:636](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/panels/curves.rs:636), `number` uses position-derived widget identities; [crates/pe-app/src/panels/curves.rs:849](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/panels/curves.rs:849), `curves_ui` draws the same Input/Output widgets after the plot has changed the selected point.

**Cause:** pending numeric text belongs to the old selection, but egui's edit state is reused for the newly selected point. Losing focus to a plot click commits the pending text; if the old and new points have the same displayed value, that commit is accepted against the new point.

**Independently reproduced:** set inner master points to `(64,128)` and `(192,128)` on the 0–255 grid. Select the first, Tab twice into Output, type `200` without Enter, then click the second. The first stays at **128** while the second changes **128 → 200**. The cross-check verifies focus enters Input and then Output before typing, and calls the real window with pointer/key events.

**Impact:** an ordinary interaction silently changes the wrong part of the curve and therefore the image. This is a separate point-selection correctness defect, not a delayed-worker reply issue. Agree with the Mac review: fix it before merge.

**Concrete fix:** bind the numeric fields' widget/edit identities to their owning channel and point, with photo/version context where needed. Resolve or cancel pending text against the captured owner before replacing that selection. A `ui.push_id` scope salted by channel and selected point prevents the reproduced cross-point transfer in the isolated check; verify the intended commit-on-leave policy as well, rather than treating loss of pending input as automatically correct.

**Regression:** `app::review_mac_crosscheck::a_typed_output_is_not_put_on_the_next_point_clicked`. It fails on the supplied implementation. With the isolated widget-ID scope, the second point stays at **128** and the check passes. The experiment was removed afterwards.

**Close before merge when:** the cross-check passes; Enter and click-away still behave intentionally; Input and Output, differing/equal displayed values, channel switches and on-image point selection are covered; one typed commit remains one Undo step.

### Reconciliation with the Mac stage review

The supplied [Mac review](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/2026-11-25-mac-stage-2-review.md) supports the same overall feature-completion assessment. It does not close the four code conditions in this report.

| Mac item | Independent disposition |
|---|---|
| **C-1, typed curve value changes another point** | Confirmed independently as **S2-A4**, above. Add to the before-merge list. |
| **B-1, preset reader waits on a substituted pipe** | Same issue as **S2-A2**. Deduplicate it; retain the before-merge fix rather than treating the Mac review as closure. |
| **C-4, Curves rounding is said to be minor** | **Disagree with the numerical bound.** S2-A3 uses actual channel-plus-master processing and gives about 94.8 perceptual 16-bit steps. Amplification happens inside Curves, by the master after the colour curves. A document-only wording correction does not close it. |
| **C-2, Escape also ends an eyedropper; C-3, Levels-off ends unrelated tools** | Useful lower-impact interaction findings. The described guard/switch paths are consistent with the inspected code; their supplied reproductions were not independently rerun here. Track them for a documented follow-up; they do not add to this report's four merge conditions. |
| **B-2, Copy from previous includes a previously edited photo only viewed today** | The code remembers any outgoing non-identity tone, while design 5.4 says “last photo edited in this session”. Record whether to preserve that promise or explicitly accept the broader behaviour. The named source photo reduces the risk of an unnoticed choice; this can remain a tracked follow-up. |

The Mac review omits S2-A1's unsafe cleanup path; no-replace creation and “no new delete” do not by themselves prevent truncation through a substituted pathname.

Before the merge decision, settle the acceptance evidence exactly as the team proposes: perform the specified PC end-to-end run or record that acceptance rests on the task-by-task checks and Ste's stated satisfaction; complete the PC review including the near-black measurement; and explicitly carry forward or commission the outstanding independent Stage 1 Tasks 5/6 read. This comparison has not performed that separate Stage 1 audit.

For FIFO closure, use the handoff's bounded child-process regression. The Mac appendix's unconditional blocking writer-open can itself hang after a corrected reader refuses the FIFO, so that appendix test needs adjustment before reuse.

### Performance and comparison evidence

The known full-tone shortfall is judged reasonably as an **explicit stage exception**: laptop bench `Lots.tif` **13.6 updates/s against 15**, and Mac live-window `Lots.tif` **23–24 against 30**. The laptop's reported live-window results meet its target. Keep the original targets and the measured shortfall in the performance backlog, as decision 164 records. I found no additional high-impact performance defect in the changed rendering/stream path.

[crates/pe-app/examples/redraw_bench.rs](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/examples/redraw_bench.rs) drives the real worker and `TileView` pacing, with bounded uploads and actual histogram work. Its `NoTextures` backend omits GPU upload/painting; its dedicated histogram scheduler is a stand-in for the app's scheduling. The separate live-window readings, with and without split view, are useful complementary evidence. The debug edit count measures successfully resolved visible-tile generations, separately from window frame rate and failed generations. These measurements should not be treated as identical workloads or independent proof of GPU presentation latency.

The Curves comparison harness is now retained in [spikes/photoshop-curves/src/main.rs](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/spikes/photoshop-curves/src/main.rs), addressing the milestone's reproducibility concern for Curves. Its method is sound for the stated cases: matching working primaries/encoding, identical point coordinates, untouched control, per-channel versus master order controls, and a pixel-by-pixel comparison over every channel. The reported mean differences **0.018 and 0.007 of an 8-bit step**, with worst **0.04**, support the chosen order and tested spline cases; the opposite order differs materially.

The Photoshop output TIFFs and screenshots are not in this archive, so those numerical outcomes and the visual checks remain team evidence. The method does not establish Photoshop equivalence for every possible curve, and attributing the residual specifically to Photoshop's internal precision is an interpretation, not something independently proven by the comparison. The earlier Levels scratch harness remains absent. These are evidence limits, not new implementation findings.

## What Looks Good

- **Curves interactions are tested through the real window.** [crates/pe-app/src/app/curve_image.rs](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/app/curve_image.rs) and [crates/pe-app/src/app/curve_keys.rs](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/app/curve_keys.rs) cover point creation, delayed replies, same-frame release/Escape, focus, arrow keys and Undo. The session tests add photo/version/document/channel lifetime checks. The precision issue in S2-A3 concerns sampled values, separately from these interaction lifetimes.
- **Drag edits retain their context.** [crates/pe-app/src/drag.rs:40](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/drag.rs:40) and the session's drag tokens prevent held controls from applying after Undo or a switch. The added panels use this common driver and central validity rules.
- **Before-and-after is isolated from saved edits.** [crates/pe-app/src/before_after.rs:47](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/before_after.rs:47) constructs a view document; [crates/pe-app/src/view/gpu_tiles.rs](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/stage2-acceptance-review/crates/pe-app/src/view/gpu_tiles.rs) keys textures by stream. The unchanged before document is reused through tone drags, and tests check shared budgets, upload fairness, clipping exclusion and cleanup. Export/preview continue to use the actual document.
- **Preset payload validation is substantial.** Size limits, bounded curves, field/range validation, portable names, Unicode normalization and newer-format refusal are covered. Applying/copying settings is one undo step and preserves film setup, profile and geometry. The preset defects above concern filesystem ownership/lifetime around that otherwise sound payload handling.
- **The common tone pipeline and frozen outputs remain intact.** The engine's tone stage continues to serve screen/export/preview/samples. Curves-input histograms are derived during the common pass where needed, and downstream-only edits leave their input histograms current. All five golden fixtures are unchanged from the milestone.
- **Acceptance evidence is candid.** The results distinguish bench and real-window measurements, record the accepted shortfall, and retain a repeatable Curves comparison generator. No additional list of low-impact style or maintenance changes is needed for this sign-off.
