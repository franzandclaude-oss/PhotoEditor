# PhotoEditor: R6-B1 cleanup check (brief)

**Snapshot:** `PhotoEditor-stage-1-foundation.zip`. The archive comment gives the commit on branch `stage-1-foundation`. The code is as at `2af846f`. The commit given is a documentation-only one after it, with the PC's results and this brief.

**What this is:** the focused check your closure verification asked for (`PhotoEditor-round-6-cleanup-closure-verification.md`). It covers one finding, R6-B1 in cleanup. Nothing else is reopened.

## What to check

Our answer is `docs/Reviews/2026-11-14-response-to-round-6-cleanup-check.md`, with handover decision 36. The commits are:
- `d46b173`: the fix;
- `2af846f`: tests and dialog wording.

1. **The rule:** export deletes nothing by name except its own temporary file. Its one `remove_file` is in `TempFile::drop`, and the response states the ownership boundary. This is Ste's choice of your conservative option:
   - Replace keeps the old file as `<dest>.replaced[.n]`;
   - on the Mac, Replace is refused on disks that can't move without replacing (exFAT, FAT), before anything changes.
2. **`crates/pe-engine/src/install.rs`:**
   - `move_no_replace` never copies;
   - `put_in_place` copies only the export's own temporary file, into a `create_new` file;
   - `copy_into_new` never removes its source, and on failure empties its own file by handle and leaves it.
3. **Why your two probes are not added:** the check-then-delete they interleave no longer exists. The permanent guards assert the absence of the delete.
4. **Your acceptance list,** mapped to tests, including the by-hand runs on exFAT disk images, and the stated limits.

## Checks

| Where | Commit | Result |
|---|---|---|
| macOS | `2af846f` | the four gates pass; **518 passed, 0 failed, 5 ignored** (2 measurements, 3 by-hand disk tests). `review_round6_signoff --locked` passes; golden 0; 21 of 21 samples in release |
| macOS, exFAT disk images | `d46b173`, `2af846f` | new-name export copied into place; Replace refused with `CantReplaceHere` and the old file unchanged; failed copy (5 MB image) leaves the source intact and an empty file; your R6-B1 tests pass |
| Windows | `170d2ad` (code as at `2af846f`) | the four gates pass; **516 passed, 0 failed, 4 ignored**. `review_round6_signoff` passes; `review_round6` 3 pass; golden 0; 21 of 21 samples |

## What we'd like back

Whether R6-B1 is closed, and your decision on stage 1 (accept, accept with conditions, or not yet). Include findings with IDs and regression tests if anything is confirmed.
