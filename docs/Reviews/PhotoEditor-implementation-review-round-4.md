# PhotoEditor — Independent Implementation Review, Round 4

**Date:** 13 November 2026  
**Input:** `PhotoEditor-stage-1-foundation.zip`  
**Snapshot:** archive comment identifies commit `33dd11162e96b37985b360b03099d6251c820bf7`; remote branch state was not checked.  
**Archive SHA-256:** `f719bbfad871084605fd58e2723e9c5ee3d139521556dcc00494ecf5e9248657`

## Executive Summary

**Overall production-readiness score: 5/10.** The project now has a credible, well-tested foundation. The earlier reviews have led to real improvements in persistence, memory ownership and separation of application decisions from the window. However, this snapshot is not a completed desktop editor, and an additional test reproduced a silent regression of successfully saved edits.

**Decision: hold the first milestone's sign-off until the persistence counter bug is fixed.** Also resolve the malformed-sidecar crash before exposing the application to user-supplied sidecars. The other two findings should be fixed before user testing of custom colour profiles.

The delivered scope is the headless foundation: TIFF reading, colour conversion, pyramids, tile rendering, edit history, sidecar storage, background work and session coordination. The actual window still displays only “No photo open” ([`crates/pe-app/src/main.rs:24`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/main.rs:24)). The handover explicitly leaves the viewer, TIFF writer and complete export workflow unfinished ([`docs/superpowers/plans/2026-11-12-handover.md:14`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/docs/superpowers/plans/2026-11-12-handover.md:14)). These are delivery gates, not newly discovered implementation defects.

### Verification and confidence

- Ran the supplied `cargo test --workspace --offline` on this Mac: **302 reported passed, 0 failed, 2 ignored**. This includes all 46 persistence integration tests.
- The real-scan smoke test returns successfully without exercising photographs when `samples/` is absent; those samples were not included. The two ignored tests are optional colour measurement and real-sample session timings.
- Added **five focused regression tests covering four findings**. All five failed against the supplied source, with the specific outcomes described below. These failures are separate from the passing original suite.
- Temporarily preserved the carried snapshot's save counter in the isolated review copy. The persistence regression then passed: the newer fallback counter became 12 instead of 3. Restored the supplied source afterwards. This validates the immediate diagnosis, not every possible counter transition.
- Windows execution, current hosted CI status, visual display colour, and real-photo performance measurements were not independently rerun. The supplied results document contains Windows measurements; those remain reported evidence.

Source links below point to the extracted review copy. Their labels give repository paths and original line numbers for engineers. Original archived files remain unchanged; the added regression file is supplied separately.

### Recommended next useful step

Make one focused engineering change that fixes **R4-B1**, adds its regression to the existing persistence suite, and establishes a monotonic counter rule across reloads, acknowledgements and fallback writes. Fix **R4-B2** while touching that counter code. Then address the two profile findings and run the original suite plus these regressions on **both Mac and Windows** at the same commit.

That evidence would support signing off the headless milestone and proceeding to the viewer. A materially higher overall production score also requires the working viewer/export path, the deferred visual colour check on both systems, and measured end-to-end performance on the 8 GB Windows laptop. Foundation tests alone do not establish those results.

## Blockers / Critical Risks

### R4-B1 — [P1] Reload can make an older save win over successfully saved newer edits

**Locations:** [`crates/pe-app/src/photo_state.rs:458`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/photo_state.rs:458), `PhotoState::open`; [line 479](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/photo_state.rs:479), carried-state installation; [line 552](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/photo_state.rs:552), `current_sidecar`; [line 169](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/photo_state.rs:169), `choose_edits`.

**Cause:** Opening initializes `count_base` from the sidecar currently on disk. Installing changes carried over a reload replaces the working sidecar and resets `revision` to 1, but does not carry over the newer snapshot's counter. A save already owned by the queue may subsequently finish with a higher counter than the reloaded photo's next save. `choose_edits` correctly trusts the higher counter, so the incorrect counter assignment becomes a persistence failure.

**Reproduced sequence:**

1. Open a fresh scan, rotate nine times, and hold its first save at the writer's real `Write` step.
2. Reload while those changes are being carried forward. Let the older queued save finish beside the scan: counter **9**, rotation **1** quarter turn.
3. Choose **Keep edits**, rotate again, then make the scan folder unwritable. The new save succeeds in the fallback folder: counter **3**, rotation **2**.
4. Restart and reopen. Both files have the same lineage. The application chooses counter 9 and displays rotation 1, silently reverting the newer saved state.

**Impact:** A successful save does not reliably survive reopening. The newer file still exists in the fallback folder at this point, so this is a selection failure and data-loss risk, not proof that its bytes were deleted.

**Concrete fix:** When installing carried edits, preserve a counter floor at least as high as `carried.save_count`, and account for any higher known counter of that same lineage. Establish one invariant: every later persisted snapshot in a lineage must have a strictly greater counter than every earlier submitted snapshot. Audit acknowledgement and discard handling against this invariant; avoid deriving ordering from a newly reset opening revision alone. Writer-side validation of counter progression can provide a second defence.

**Acceptance:** `reloaded_carried_edits_should_win_over_an_older_save_beside_the_scan` must pass. Extend it to cover repeated reloads, an already existing sidecar, acknowledgement before/after reload, and both directions of fallback handover. Restart must restore the newest versions, names, metadata and document, not just the rotation.

### R4-B2 — [P2, release blocker for untrusted sidecars] A stored counter can panic during autosave

**Locations:** [`crates/pe-sidecar/src/format.rs:119`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/format.rs:119), `Sidecar::validate`; [`crates/pe-app/src/photo_state.rs:552`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/photo_state.rs:552), `PhotoState::current_sidecar`.

**Cause and reproduction:** A sidecar with `save_count = u64::MAX` passes validation and loads normally. Make one edit and fire autosave. The unchecked `count_base + revision` panics with “attempt to add with overflow” on the calling session/UI thread in the default test build.

**Impact:** This violates the requirement that bad files produce an error rather than a panic. A crafted or corrupted sidecar can interrupt the application. With overflow checks disabled, the addition instead wraps; that release-build consequence follows from the arithmetic and was not separately executed here. Wrapping also breaks the ordering that decides which saved edits win.

**Concrete fix:** Treat persisted counters as untrusted. Use checked arithmetic with an explicit recoverable failure or a controlled new-lineage transition that preserves the old edits. Define validation and exhaustion rules together with the R4-B1 ordering fix. Simply using wrapping or saturating arithmetic does not preserve strict ordering.

**Acceptance:** The supplied `valid_stored_save_counter_should_not_panic_on_edit` must pass through a defined safe handling path. Add boundary cases near the maximum under both normal test and release settings; no panic, wrapped counter, or ambiguous fallback tie is acceptable.

## Moderate Improvements

### R4-M1 — [P2] Accepted profile/version combinations can make every subsequent save fail

**Locations:** [`crates/pe-app/src/worker.rs:778`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/worker.rs:778), `read_profile`; [`crates/pe-sidecar/src/format.rs:19`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/format.rs:19), JSON/profile limits; [`crates/pe-sidecar/src/store.rs:665`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-sidecar/src/store.rs:665), `save_with`; [`crates/pe-app/src/photo_state.rs:644`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/photo_state.rs:644), `add_version`.

**Cause:** The input limit permits a 16 MiB ICC profile, but it is base64 encoded into `edit.json`, whose entire limit is also 16 MiB. Each named version serializes its own copy. The application accepts these changes before checking whether the resulting sidecar can be saved.

**Two reproductions:**

- A readable sRGB profile padded to **13 MiB**, below the accepted profile limit, becomes over 17 MiB in base64. The choice is accepted; every save then fails with “The edits are too large to save.”
- A readable profile padded to **1 MiB** saves successfully with one version. Creating **13 versions**, well below the permitted 1,000, makes saving fail for the same reason.

Padding here creates deterministic fixtures that the application's ICC parser actually accepts; the finding does not assume all real profiles are this large. The second case demonstrates that lowering only the single-profile limit is insufficient.

**Impact:** Ordinary supported actions can move a saveable photo into a persistently unsaveable state. The queue holds failures and the close gate warns, which limits silent loss. There is also a related memory cost: `Custom.icc_base64` is an owned `String` ([`crates/pe-engine/src/doc.rs:55`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-engine/src/doc.rs:55)); `PhotoState::edit` deep-clones it for each history state ([line 591](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/photo_state.rs:591)). That growth is outside the pixel-memory ledger.

**Concrete fix:** Enforce the complete serialized sidecar budget before accepting a profile or adding a version, with a clear refusal that leaves the previous working state intact. For the durable design, share immutable profile data across history states and store each distinct profile once per sidecar, referenced by identifier. Introduce the latter with an explicit file-format migration. Do not solve this by merely removing the JSON limit.

**Acceptance:** Both `accepted_custom_profile_should_remain_saveable` and `adding_allowed_versions_should_not_make_the_profile_unsaveable` must pass through either successful persistence or an explicit refusal before the unsaveable state becomes current. The supplied tests currently demonstrate acceptance followed by failure; adapt their assertions to the chosen refusal API. Measure retained memory during repeated edits with a moderately sized custom profile.

### R4-M2 — [P2] A slow profile read overwrites a newer profile choice

**Locations:** [`crates/pe-app/src/session.rs:424`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/session.rs:424), `Action::ChooseProfileFile`; [`crates/pe-app/src/worker.rs:446`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/worker.rs:446), parallel `ReadProfile` work; [`crates/pe-app/src/session.rs:975`](/Users/ste.r/Documents/Codex/2026-11-12/i-have-a-project-i-would-5/work/PhotoEditor-stage-1-foundation/crates/pe-app/src/session.rs:975), `Done::ProfileRead` handling.

**Cause and reproduction:** Results are identified only by the open photo, not by the individual choice request. Hold the first read of sRGB, request Adobe RGB, and let Adobe RGB finish and become current. Release the first read. Its late result replaces Adobe RGB with sRGB. The regression uses the real worker and session, holding only the first job at the existing hook.

**Impact:** Completion order overrides user intent and can autosave an unintended colour interpretation. Photo identity protects another photo, but does not protect newer choices or another named version of the same photo.

**Concrete fix:** Give each profile-selection request a token and intended version identity. Apply a result only if it is still the latest applicable selection for that version. Invalidate pending selections when another profile choice, undo/discard, or version switch supersedes them. Cancellation can reduce wasted work, but the result guard is still necessary.

**Acceptance:** `last_profile_choice_should_win_when_reads_finish_out_of_order` must pass. Also cover a pending file read followed by a built-in profile choice, version switch, and undo/discard. An unrelated rotation should remain intact. The supplied ordering test ran on this Mac; it returns early on hosts with fewer than three available logical CPUs.

## What Looks Good

**The three Round 3 findings have been implemented and have relevant passing coverage.**

| Previous finding | Evidence in this snapshot |
|---|---|
| R3-B1: keeping abandoned edits aside must preserve the recoverable backup | `keep_backup` copies rather than moves the canonical backup; `save_with` retains it until replacement. Fault and recovery tests in `crates/pe-sidecar/tests/sidecar.rs`, including the post-copy failure hook, pass. |
| R3-B2: acknowledgements must identify the exact saved snapshot | `Saved.written: Arc<Sidecar>` and `PhotoState::acknowledge` use the actual written sidecar. `discard_after_an_overlapping_save_restores_what_was_written` passes with names, metadata and document changes. |
| R3-M1: large LZW buffers need a process-wide bound | `CachedStrip` owns its `StripPermit` for the buffer's lifetime. The gate/allocator tests in `crates/pe-io/tests/strip_gate.rs` and `crates/pe-engine/tests/strip_gate.rs` pass, including release and cancellation paths. |

**Session coordination is testable at the right level.** `crates/pe-app/src/session.rs` owns saving, leaving, reload and close decisions. The 46 integration scenarios drive the real worker, save queue, disk writer and filesystem. This made the new persistence failure reproducible without constructing a second implementation in the tests.

**Persistence has strong local failure handling.** `crates/pe-sidecar/src/store.rs::save_with` uses separate temporary files, validates before promoting a main file to backup, preserves abandoned lineages, syncs written containers and cleans up its temporary files. `SaveQueue` takes immediate ownership of a complete request and retains failed saves. These are substantive protections, even though R4-B1 exposes a remaining ordering error above the file-write layer.

**Large image ownership is disciplined.** `crates/pe-engine/src/memory.rs`, `raster.rs` and `scan.rs` attach reservations to actual pixel buffers and share scans through `Arc`. Rebuilds read immutable level 0; `level0_only` avoids retaining reduced/infrared data for future export work. TIFF structural checks and bounded strip decoding have meaningful malformed-input tests.

**Rendering and colour conversion have useful invariants.** The tile cache distinguishes scan identity, input profile and reduced-level provenance. Export row rendering bypasses that cache. Colour links use dedicated Little CMS contexts with caching disabled for shared transforms, and existing tests cover precision, unbounded working values and deterministic quantization. The actual display/window colour path remains a separate unverified gate.

**Security scope is appropriate to a desktop editor.** No hardcoded credential finding emerged from the implemented sources. There is no database, login service or server endpoint in this snapshot to assess for injection or authorization gaps. The relevant boundary is untrusted image/profile/sidecar content and safe local persistence; R4-B2 addresses a confirmed failure at that boundary. This review did not include a live dependency-advisory scan or fuzz campaign.

### Engineer handoff

The accompanying `PhotoEditor-review-regressions.rs` uses the repository's existing `crates/pe-app/tests/common/mod.rs` harness. Copy it to `crates/pe-app/tests/review_regressions.rs`, then run:

```sh
cargo test -p pe-app --test review_regressions -- --test-threads=1
```

At the reviewed snapshot, **all five tests fail as expected**. The report describes the production fixes and any assertions that should change when explicit refusal replaces acceptance. The accompanying logs record the passing original suite and the failing review regressions. No production fix has been applied to the supplied source.
