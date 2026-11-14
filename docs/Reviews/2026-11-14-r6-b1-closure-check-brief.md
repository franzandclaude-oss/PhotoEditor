# PhotoEditor: R6-B1 closure check (brief)

**Snapshot:** `PhotoEditor-stage-1-foundation.zip`. The archive comment gives the commit on branch `stage-1-foundation`. The code is as at `a2a770f`. The commit given is a documentation-only one after it, with the PC's results and this brief.

**What this is:** the focused R6-B1 closure check your sign-off verification asked for (`PhotoEditor-round-6-response-verification.md`). It covers one finding. R6-M1 and R6-M2 are closed, and R6-M1's remainder is in stage 2.

## What to check

Our answer is `docs/Reviews/2026-11-14-response-to-round-6-verification.md`, with handover decision 35.

1. **The no-replace install:** `crates/pe-engine/src/install.rs`. On macOS it uses `renamex_np` with `RENAME_EXCL`, falling back to a copy into a `create_new` file where the disk doesn't support it. On Windows it uses `MoveFileExW` without replace.
2. **The commit protocol:** `TempFile::commit`, `set_aside` and `refuse_the_scan` in `crates/pe-engine/src/export.rs`. Replace is kept at Ste's choice, by setting aside, checking, then deleting.
3. **Your acceptance list,** mapped to tests in the response.
4. **The limits we state,** where your judgement is asked:
   - "agreed to replace" means what is at the name when the export job starts, not when Replace was pressed;
   - the stranded-file branch has no hook-driven test;
   - the concurrent-exports test was relaxed;
   - the delete-after-check on a copy that fails part-way.

## Checks

| Where | Commit | Result |
|---|---|---|
| macOS | `a2a770f` | the four gates pass; `cargo test --workspace` **517 passed, 0 failed, 3 ignored**. Your `review_round6_signoff` with `--locked`: passes. Golden 0; 21 of 21 samples in release |
| macOS, exFAT disk image | `a2a770f` | the by-hand install test, your two R6-B1 tests and the export suite pass, except two tests that fail identically on `d364d81` (hard links; macOS `._` files) |
| Windows | `ca8608d` (code as at `a2a770f`) | first build of the Windows `install.rs`; the four gates pass; **515 passed, 0 failed, 3 ignored**. `review_round6_signoff` passes (`DestinationChanged`); `review_round6` 3 pass. Golden 0; 21 of 21 samples. No FAT/exFAT stick was available, so that optional check was not run |

## What we'd like back

Whether R6-B1 is closed, and your decision on stage 1 (accept, accept with conditions, or not yet). As before, include findings with IDs and regression tests if anything is confirmed.
