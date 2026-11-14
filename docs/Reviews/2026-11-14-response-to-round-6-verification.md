# Response to the round 6 sign-off check

> **Superseded on the cleanup step** by `2026-11-14-response-to-round-6-cleanup-check.md` (decision 36): Replace no longer deletes the old file, and the copy fallback no longer moves a file. The rest stands.

**Date:** 14 November 2026
**Check answered:** the independent focused sign-off check, `PhotoEditor-round-6-response-verification.md`. Snapshot `87fffb7`, code as at `d364d81`. Verdict: not yet, 7/10. R6-B1 is still open at P1. R6-M1's core defect and R6-M2 are closed.

**Commit:** `a2a770f`. Handover decision 35.

**Regressions:**
- The check's `crates/pe-engine/tests/review_round6_signoff.rs`, unchanged.
- In `crates/pe-engine/tests/export.rs`, five new tests:
  - `a_file_arriving_at_a_new_destination_after_the_last_check_is_kept`
  - `replace_puts_the_export_where_the_approved_file_was`
  - `a_different_file_swapped_in_for_the_approved_one_is_kept`
  - `the_moved_scan_swapped_in_for_the_approved_file_is_kept`
  - `an_approved_file_gone_before_the_end_is_simply_not_there_to_replace`
- In the new `crates/pe-engine/src/install.rs`, four unit tests and one test run by hand.

## Summary

The finding is accepted. The check's test was added unchanged and failed as reported: `Ok(())`, with the original replaced. It now passes, and so do the earlier round 6 tests.

The fix is the one the check asks for: **the export is put in place by a move the system itself makes refuse an existing file**. There is no longer a check followed by a replacing rename.

Ste chose to **keep Replace**, through a protocol that never overwrites a file it was not agreed to replace. The interim alternative of always requiring a fresh name was not taken.

The R6-M1 and R6-M2 closures and the stage 2 timing for R6-M1's remainder are noted. Nothing there was changed.

## The change

**`install.rs`, `move_no_replace(from, to)`** moves `from` to `to` only if nothing is at `to`. Otherwise it returns `AlreadyExists` and leaves both files as they are:

| System | How |
|---|---|
| macOS | `renamex_np` with `RENAME_EXCL` |
| macOS, where the disk does not support that (exFAT, FAT) | copy into a file opened with `create_new` (`O_EXCL`), so it is made only if the name is free; then remove the source. Each removal is of the file this made or read, checked by identity and modified time first |
| Windows | `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`, which refuses an existing file on every filesystem |

It reports the file that was moved, as it was at `from` and as it now is at `to`. After a copy these differ, which matters for Replace on exFAT (below).

**Evidence for the fallback.** On a throwaway exFAT disk image on the Mac, `renamex_np` with `RENAME_EXCL` returned `EEXIST` onto an existing file and `ENOTSUP` onto a free name, and hard links were unsupported. That is why the fallback is a copy, and why there is no hard-link step.

On that image, with the code at `a2a770f`:
- `install_on_the_given_disk` passes;
- your test and the earlier `review_round6` engine test pass;
- the export suite passes except two tests, which fail identically on the code at `d364d81`. `scan_swapped_in_before_rename_is_refused` makes a hard link, which exFAT can't. `cancel_removes_only_its_own_temp` counts leftover files, and macOS adds `._` companion files on exFAT.

The image used the system's own exFAT driver, as a USB stick does, but it was not a physical stick.

**Export (`export.rs`):**
- *Start* (`refuse_the_scan`, now returning what is at the destination): as before, refuse the scan by its loaded identity and by its name. In addition, an existing destination whose identity or modified time is unknown is refused, since a replacement of it could not be checked. Otherwise the file there now is recorded as the one agreed to replace, if any.
- *Second check:* unchanged, with its hooks.
- *Commit* (`TempFile::commit`):
  - **Nothing was agreed to replace:** `move_no_replace` into the destination. If anything is there by then, the export stops with the new `DestinationChanged` error, and that file is left untouched.
  - **Replace:**
    1. What is at the destination is moved aside, no-replace, to the first free `<dest>.replaced[.n]`. This is the same naming the edits files use, and visible, not hidden.
    2. It is checked to be the file agreed to. This compares the file as it was read, so a copy on exFAT still counts.
    3. If it isn't, it goes back, no-replace, and the export stops with `DestinationChanged`.
    4. If it is, the export is moved in, no-replace.
    5. The set-aside file is deleted only once the export is in place, and only if it is still the file set aside.
    6. If the export can't be moved in, the set-aside file goes back.
  - If any file can't be put back because something arrived meanwhile, it stays at its `.replaced` name, and the message says so: "The file that was there is kept as …".
  - The Replace dialog's wording ("The file there now stays as it is until the new one is complete") is still true.

**The new message:** "Another file arrived at … while exporting, so nothing was replaced. Export again to choose what to do."

## Your acceptance list

| Asked for | Where |
|---|---|
| The supplied regression passes unchanged on macOS and Windows | `review_round6_signoff.rs`: passes on macOS (also with `--locked`); **Windows on the PC** (Next) |
| A new non-source destination arriving in the same interval is preserved, with a recoverable conflict | `a_file_arriving_at_a_new_destination_after_the_last_check_is_kept` (`DestinationChanged`, the arrival intact, no leftovers). For Replace: `a_different_file_swapped_in_for_the_approved_one_is_kept` and `the_moved_scan_swapped_in_for_the_approved_file_is_kept` |
| Existing source-identity, alias/link, pre-check replacement, unknown-identity and moved-scan-elsewhere tests stay green | all pass unchanged (`review_round6.rs`, `a_renamed_scan_is_still_refused_as_the_destination`, `link_at_destination_does_not_reach_the_scan`, `scan_swapped_in_before_rename_is_refused`, `without_the_scans_identity_an_existing_file_is_never_replaced`, `a_renamed_scan_still_exports_elsewhere`) |
| Cancellation and the replacement path preserve all bytes and clean up only export-owned temporary files | `cancel_removes_only_its_own_temp`, `failed_export_keeps_the_existing_destination`, `replace_puts_the_export_where_the_approved_file_was`, `an_approved_file_gone_before_the_end_is_simply_not_there_to_replace`. The leftover check now also catches `.replaced` files |

## Stated limits

1. **What "agreed to replace" means.** It is whatever is at the name when the export job starts, not the file shown when the user pressed Replace. A file arriving between the click and the job starting (normally a fraction of a second) would be replaced. The scan itself is still refused at that point, by identity, so this can't touch the original. Closing it fully would mean the dialog recording the file it asked about and passing it to the export. That is a change through the app, offered as a choice if you judge it needed before sign-off.
2. **The stranded-file path has no automated test.** That is the branch where a set-aside file can't be put back because something arrived in that instant. There is no hook between those two steps. It rests on `move_no_replace`'s tested guarantee, which applies to every move in the protocol, and on reading the code.
3. **`concurrent_exports_to_one_destination`** now expects either:
   - one export in place and the other stopping with `DestinationChanged` (before, the second replaced the first), or
   - both succeeding, when they happen to run one after the other.

   It therefore no longer guards no-replace by itself. The guard is `a_file_arriving_at_a_new_destination_after_the_last_check_is_kept`.
4. **Copy fallback, failure in the middle of a copy.** The partly made file is removed only if it is still the one this made. A file swapped in at that same instant is left. A delete by name after an identity check is the one check-then-act step left, and it only runs when a copy fails part-way.
5. **Windows.** `rename_excl` for Windows has not been compiled: the Mac can't build the Windows target because of its C dependencies. Its first build and run are on the PC.

## Results

| Where | Commit | Result |
|---|---|---|
| Mac, the four gates | `a2a770f` | fmt, clippy, licences pass; `cargo test --workspace` **517 passed, 0 failed, 3 ignored** (507 at the snapshot, plus 10; the third ignored test is the run-by-hand install test) |
| Mac, release | `a2a770f` | golden largest difference 0; 21 of 21 samples pass |
| Mac, exFAT image | `a2a770f` | as above |
| Windows (the PC) | `ca8608d` | fmt, clippy, licences pass (the first build of the Windows `install.rs`); `cargo test --workspace` **515 passed, 0 failed, 3 ignored**, as expected. `review_round6_signoff --locked`: passes, the commit returning `Err(DestinationChanged { .., kept_at: None })`. `review_round6` (pe-app, pe-engine): 3 pass. `install` unit tests: 4 pass, the by-hand one ignored |
| Windows, release | `ca8608d` | golden largest difference 0; 21 of 21 samples pass, byte for byte unchanged |
| Windows, FAT/exFAT stick | | not run: no stick on the PC (optional) |

## Next

1. **On the PC (handover step 10):**
   - `git pull`;
   - the four gates (expected 515 passed: the Mac's 517, less two Mac-only sidecar tests and one Mac-only export test, plus one Windows-only export test);
   - `cargo test -p pe-engine --test review_round6_signoff --locked -- --nocapture`;
   - `cargo test -p pe-app -p pe-engine --test review_round6`;
   - golden and samples in release;
   - optionally, with a FAT or exFAT USB stick: `PE_INSTALL_DIR=<drive> cargo test -p pe-engine --lib install_on_the_given_disk -- --ignored`. Windows uses `MoveFileExW` on every filesystem, so this is a confirmation, not a separate path.
2. **Then the focused R6-B1 closure check** by the independent reviewer, on the commit with the PC's results.
3. **Then Ste's decision on stage 1.**
