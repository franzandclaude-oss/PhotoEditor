# PhotoEditor: focused sign-off check after round 6 (brief)

**Snapshot:** `PhotoEditor-stage-1-foundation.zip`. The archive comment gives the commit on branch `stage-1-foundation`. The code is as at `d364d81`. The commit given is a documentation-only one after it, recording the PC's results and this brief.

**What this is:** the focused check your round 6 report proposed (`PhotoEditor-stage-1-acceptance-review-round-6.md`, 7/10, not yet). It returns the fixed commit with the minimum sign-off package you set out. Please don't reopen findings you closed (R5-M3, IH-14, IH-9) or rerun unrelated work.

## What to check

Our answer is `docs/Reviews/2026-11-14-response-to-round-6-review.md`, with handover decision 34. The commits are:
- `977ac83`: the three fixes, with your tests unchanged;
- `6c9e114`: R6-B1 fails safe where a file's identity is unknown;
- `d364d81`: the mid-export rename test split by platform.

1. **R6-B1:** `refuse_the_scan` in `crates/pe-engine/src/export.rs`, and `identity_at` in `source.rs`. Check it against your acceptance list. The response maps each item to a test. Two decisions to judge:
   - **Ste's choice:** a scan moved or renamed while open still exports to any other name, rather than being refused as changed. Export reads pixels from memory, and only the original itself is protected, wherever it is.
   - **Fail-safe:** where either file's identity is unknown, an existing destination is refused and a new one is written.
2. **R6-M1:** `read_display_profile` in `crates/pe-app/src/display_profile.rs`. The silent fallback and the tile retry are recorded as a stage 2 open item, not changed. Please say if you judge that timing wrong.
3. **R6-M2:** `FrameRate::longest_gap` in `crates/pe-app/src/debug.rs`, and the laptop readings taken again with the corrected readout (results file, Task 17 → Windows; the response's Results table).

## Checks

- **macOS** at `d364d81`: the four gates pass; `cargo test --workspace` **507 passed, 0 failed, 2 ignored**. Your `review_round6` command, with `--locked`, gives 3 passed. In release, golden largest difference 0 and 21 of 21 samples pass (at `6c9e114`; no engine code has changed since).
- **Windows** at `d364d81`: the four gates pass; **505 passed, 0 failed, 2 ignored**. Of the Mac's 507, two sidecar tests and one export test are Mac only. The Windows-only `the_held_scan_cannot_be_renamed_onto_the_destination_during_export` passed on its first run. `review_round6` gives 3 passed; golden 0; 21 of 21 samples.
- **Laptop drag readings with the corrected readout:**
  - at 100%: 60 to 61 frames a second, longest gap 18 to 42 ms;
  - while exporting: 61 to 62 frames a second, longest gap 26 to 64 ms.

## What we'd like back

Your decision on stage 1 (accept, accept with conditions, or not yet), and whether R6-B1, R6-M1 and R6-M2 can be closed. As before, include findings with IDs and regression tests if anything is confirmed.
