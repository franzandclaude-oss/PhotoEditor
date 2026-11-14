# Response to the R6-B1 closure check (cleanup)

> **Outcome:** the independent final check (`PhotoEditor-stage-1-final-signoff-verification.md`) closed R6-B1 and recommended accepting stage 1 with conditions, 8/10. Ste accepted stage 1 on 14 November.

**Date:** 14 November 2026
**Check answered:** the independent R6-B1 closure check, `PhotoEditor-round-6-cleanup-closure-verification.md`. Snapshot `aee3470`, code as at `a2a770f`. Verdict: not yet, 7/10. R6-B1 is still open at P1, now in cleanup: check-then-delete when the `.replaced` backup is removed, and when the copy fallback removes its source.

**Commits:**
- `d46b173`: the fix;
- `2af846f`: the USB-disk test made Mac only, a by-hand failed-copy test, and the dialog wording.

Handover decision 36. This supersedes decision 35 and `2026-11-14-response-to-round-6-verification.md` on the cleanup step only.

## Summary

Both reproductions are accepted. The flaw is the one the check names: a delete by name after a check can reach a file that arrived at that name in between, and a further check before the delete would only move the gap.

The fix is the check's conservative option, chosen by Ste: **the export deletes nothing by name except its own temporary file.**
- **Replace keeps the old file**, at `<dest>.replaced`, `.replaced.2` and so on, and the Replace question now says so.
- **The copy fallback is no longer a move.** Where a disk can't move without replacing (on the Mac, exFAT and FAT), a new export is copied into a newly made file. Replace is refused there before anything changes.
- **The native no-replace install is unchanged.**

## The change

**`install.rs`** has no deletes:

| Function | What it does |
|---|---|
| `move_no_replace` | `renamex_np` with `RENAME_EXCL` on macOS, `MoveFileExW` without replace on Windows. Where the disk can't (macOS: `ENOTSUP`, `EOPNOTSUPP`, `EINVAL`), it returns `ErrorKind::Unsupported` and does nothing. It never copies |
| `put_in_place` (the export's own temporary file only) | `move_no_replace`. On `Unsupported`, `copy_into_new`, reporting `Placed::Copied` so that the caller removes its own temporary file |
| `copy_into_new` | copies into a file opened with `create_new`, so it is made only if the name is free. It never removes its source. If the copy fails part-way, it empties the file it made through that file's own handle (`set_len(0)`) and leaves it there |

**`export.rs`, `TempFile::commit`:**
- **A new name:** `put_in_place`. Anything that has arrived by then is left there (`DestinationChanged`).
- **Replace:**
  1. What is at the destination is set aside with `move_no_replace` to the first free `<dest>.replaced[.n]`.
  2. It is checked against the file agreed to. If it isn't that file, it goes back, no-replace.
  3. The export is put in place, no-replace.
  4. **The set-aside file is kept.** Nothing deletes it.
  5. If the export can't be put in place, the set-aside file goes back if its name is free. Otherwise it stays, and the error says where (`kept_at`).
  6. On a disk where `move_no_replace` is unsupported, the set-aside step returns `CantReplaceHere` before anything has changed: "This disk can't replace … safely. Export under a new name, or move the old file away first."

**`TempFile::drop`** remains the export's one delete, of its own temporary file, when the export was cancelled, failed or was copied into place. Its ownership boundary:
- the file was created by this export with `create_new`;
- it sits under a hidden name with 64 random bits;
- nothing else is told that name.

After a move into place it is not removed, because there is nothing there: `Placed::Moved` marks it done. `grep` for `remove_file`, `remove_dir` and plain `rename` in `export.rs` and `install.rs` finds only this one.

**App:** the Replace question reads "Replace …? The file there now is kept beside the new one, with .replaced added to its name."

## Your two probes

They can't be kept unchanged, and they would not test anything if they were:
- **The backup probe** intercepts `stamp_at` in `export.rs` before the backup's deletion. That call and that deletion no longer exist, so the injection never fires and the test would pass without testing anything.
- **The copy probe** asserts its injection happened ("the arrival was not injected"). It relies on `copy_into_new` reading its source's identity before removing it. `copy_into_new` no longer removes its source, so it has no reason to read it, and the probe's own guard fails.

The permanent guards assert that the delete is absent, rather than test its timing:
- `replace_keeps_the_old_file_as_replaced`: the old file is still there, as `dest.tif.replaced` and then `.replaced.2`;
- `the_copy_never_removes_its_source`.

Both failed on `a2a770f` and pass now. With no delete there is no interval to probe.

## Your acceptance list

| Asked for | Where |
|---|---|
| Both new tests pass, or equivalent permanent hooks | see above: `replace_keeps_the_old_file_as_replaced`, `the_copy_never_removes_its_source` |
| Earlier source-identity, destination-arrival, replacement, cancellation and preservation tests stay green | all pass: `review_round6.rs`, `review_round6_signoff.rs`, and the export suite, whose Replace tests were updated only to expect the kept `.replaced` file |
| Failed-copy cleanup exercised | `a_failed_copy_leaves_its_own_file_empty`, run by hand with `PE_SMALL_DISK`. On a 5 MB exFAT disk image, an 8 MB copy fails, the source is intact, and an empty file is left at the new name |
| Retained-backup and rollback-conflict paths exercised | `replace_keeps_the_old_file_as_replaced`. `a_file_arriving_after_the_old_one_is_set_aside_keeps_both` covers rollback: a new hook, `before_install`, puts a file at the name after the old one is set aside, and the result is `DestinationChanged { kept_at: Some(dest.tif.replaced) }`, with both files intact. That was the untested stranded branch from the previous response |
| Both platforms, and any fallback still enabled; a disabled fallback fails before destructive work | macOS here, Windows on the PC (Next). The fallback for new names, and the refusal of Replace, were run on an exFAT disk image (below) |

**exFAT disk image on the Mac, at `d46b173`:**
- `install_on_the_given_disk`: `put_in_place` refuses an existing file and copies into a free name; `move_no_replace` reports `Unsupported`.
- `on_a_disk_that_cannot_move_safely_replace_is_refused_first`, run by hand with `TMPDIR` on the image: a new-name export is copied into place with no temporary file left, and Replace returns `CantReplaceHere` with the old file unchanged.
- Your two R6-B1 tests pass there.
- In the export suite, the four Replace tests return `CantReplaceHere`, as designed, and the two tests known to be limited by exFAT (hard links, `._` files) fail as before.

The image used the system's own exFAT driver but was not a physical stick.

## Stated limits

1. **`.replaced` files collect,** one per Replace of the same name, up to `.replaced.1000`, after which Replace fails with "Couldn't save". Ste deletes them when he likes. The Replace question says the old file is kept.
2. **A failed copy on exFAT or FAT (Mac) leaves an empty file at the new name.** The next export to that name asks Replace, which that disk refuses, so the empty file has to be deleted by hand. The "Couldn't save" message doesn't mention it.
3. **When Replace's approval is taken:** it is still taken when the export job starts. As you asked, this is now an explicit follow-up in the handover's Open items, for stage 2: the dialog records the file it asked about.
4. **The concurrent-exports test** stays as you judged it.
5. **R6-M1's remainder** stays in stage 2, as agreed.

## Results

| Where | Commit | Result |
|---|---|---|
| Mac, the four gates | `2af846f` | fmt, clippy, licences pass; `cargo test --workspace` **518 passed, 0 failed, 5 ignored** (2 measurements, 3 by-hand disk tests) |
| Mac, release | `d46b173` | golden largest difference 0; 21 of 21 samples pass |
| Mac, `review_round6_signoff --locked` | `d46b173` | passes |
| Windows (the PC) | `170d2ad` | fmt, clippy, licences pass; `cargo test --workspace` **516 passed, 0 failed, 4 ignored**, as expected. `review_round6_signoff --locked`: passes (`DestinationChanged`, the original kept); `review_round6` (pe-app, pe-engine): 3 pass |
| Windows, release | `170d2ad` | golden largest difference 0; 21 of 21 samples pass, byte for byte unchanged |

## Next

1. **On the PC (handover step 11):**
   - `git pull`;
   - the four gates (expected 516 passed, 4 ignored: the Mac's 518, less two Mac-only sidecar tests and one Mac-only export test, plus one Windows-only export test; the USB-disk export test is Mac only);
   - `review_round6_signoff --locked` and `review_round6`;
   - golden and samples in release.
2. **Then a focused check** by the independent reviewer of this cleanup change.
3. **Then Ste's decision on stage 1.**
