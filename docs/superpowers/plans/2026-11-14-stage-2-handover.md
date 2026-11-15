# Handover: stage 2 build (tone and colour)

Read this first on either machine. Started 15 November 2026 with Task 1, on branch `stage-2-tone-colour` (from `1121207`, the accepted plan). The plan is `docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md`. The stage 1 handover (`2026-11-12-handover.md`) is kept until Ste says otherwise; its decisions 31 to 36 on export still stand, and decision 36 above all: **export deletes nothing by name except its own `create_new` temporary file.**

## On the PC, in this order

1. **Get up to date.** `git pull` on `stage-2-tone-colour` (once Ste has said it may be pushed). `samples/` and `spikes/` as before.
2. **Check the build.** The four gates: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check licenses`. Expected on Windows: **533 passed, 0 failed, 4 ignored**. This is worked out, not yet run: the Mac's 537, less its two Mac-only sidecar tests, its one Mac-only export test and Task 1's two Unix-only failed-copy tests, plus the one Windows-only export test. If the PC's count differs, find out why before going on.
3. **Task 1's checks.** `cargo test -p pe-engine --test export` and `cargo test -p pe-app --test exporting` (all pass); `cargo test --release -p pe-engine --test golden --test samples` (golden 0, 21 of 21: export's signature changed, its pixels didn't); `git diff --exit-code crates/pe-engine/tests/golden/` (no change).
4. **Task 1 by hand (with Ste if he likes).** Open any scan, press *Export…*:
   - Export to a new name: it goes at once, as before.
   - Export to the same name again: "Replace …?"; *Replace* keeps the old file as `.replaced`, as before.
   - Type the scan's own file name in its own folder: the window says it would overwrite the original, and nothing is exported.
   - **The new question:** export a big file (120 TIFF preset) to a new name, and while it runs, export again to the same name. The second was checked while the name was free, so when its turn comes the name is taken: the top bar says "A file called {name} appeared before the export started. Replace it?" *Replace* replaces it (keeping the first as `.replaced`); *Cancel* drops it. (When a file you had agreed to replace changes instead, it says "{name} changed since you chose to replace it. Replace it now?") Ask the question, then open another scan: the question goes, and the top bar says "{name} wasn't exported: the photo was closed before you answered."
   Record the result here and in the plain version.

## Where things stand

| Task | State |
|---|---|
| 1 Carried conditions in export (S2-F1, S2-F2, S2-F3) | **Built** (Mac, 15 November, `c4c324a`), plan-match review passed (the three declared deviations accepted); the code-quality review's fixes in the next commit: 537 passed, 0 failed, 5 ignored; licences ok. Not yet run on the PC |
| 2 onwards | Not started |

**What Task 1 did.**
- *S2-F1, confirmation.* The export window does no file work. *Export* sends `Action::CheckDestination`; the worker (`Job::CheckDestination`) makes the folder and calls the engine's `destination_now`, which says `Absent`, `Present(stamp)` or `Unusable(why)` (a folder, a broken link, a file whose identity or time the system won't give, or the scan by identity). The answer goes worker → session → `Effect::DestinationChecked` → app → window, only for the open photo and only for the window's newest check. `Absent` exports at once with `Destination::Absent`; `Present` asks "Replace …?" and exports with `Destination::Confirmed(stamp)`; `Unusable` shows why. The request carries `expected`; the engine compares it with what is there at the start, before anything is written, and returns `ConfirmAgain`. The worker reports it typed (`ExportFailure::ConfirmAgain`), and the session keeps what the export was of (the document as it was, the settings, the destination; not the scan) and asks in the top bar. *Replace* runs a fresh check on the open photo: a free name exports without asking, a file there is replaced with its new stamp, anything unusable is shown. The export is then made again from the open photo and queued by the usual rules (`queue_answer`).
- *S2-F2, failed copy.* **Mac only in practice:** on Windows `copy_into_new` never runs, because `MoveFileExW` never replaces and `unsupported()` is always false there, so the export is always moved into place. The two `#[cfg(unix)]` failed-copy tests therefore cover a path Windows never takes. Windows' own gap is unchanged from stage 1: a move to another volume fails and gives the plain `SaveFailed`. `copy_into_new` says what it left (`Left::Nothing`, `Emptied`, `Incomplete`), `put_in_place` passes it on, and `TempFile::commit` turns a made file into `LeftIncomplete { dest, emptied }`: "Couldn't finish saving {name}: an empty (or incomplete) file was left with that name. Delete it, or export under a new name." No file made gives the ordinary export error. Cleanup is still through the handle only.
- *S2-F3, out of names.* `set_aside` returns `TooManyKept` when `.replaced` and `.replaced.2` to `.replaced.1000` are all taken: "There are already 1,000 kept copies of {name} (files ending .replaced). Delete some, or export under a new name." `can_keep_old` lets the window (and the top-bar recheck) say so before exporting; it is advisory, and `set_aside` still decides with its no-replace move. No `.replaced` file is ever overwritten.
- *No new delete anywhere.* The only `remove_file` in export is still `TempFile::drop`.

**exFAT disk-full check (the reviewer's own completion check for S2-F2), 15 November on the Mac.** A 16 MB exFAT disk image made with `hdiutil`, filled to under 4 MB free; `PE_SMALL_DISK=/Volumes/PESMALL cargo test -p pe-engine --lib a_failed_copy_leaves_its_own_file_empty -- --ignored --nocapture` passed and printed:

> copy_into_new failed: No space left on device (os error 28) (Emptied left); the export reports: Couldn't finish saving copy: an empty file was left with that name. Delete it, or export under a new name.

The file `copy` was left at 0 bytes and the 8 MB source was intact. The image was then detached and deleted. On the same image, `TMPDIR=/Volumes/PESMALL/ cargo test -p pe-engine --test export -- --include-ignored`: Task 1's tests pass there (the hard-link part of `destination_now_names_…` aside), and so does `on_a_disk_that_cannot_move_safely_replace_is_refused_first`. The failures are all the disk: Replace refused (`CantReplaceHere`, accepted stage 1 behaviour) in the four Replace tests, no hard links (`scan_swapped_in_before_rename_is_refused`, the hard-link line of `destination_now_names_…`), macOS `._` files (`cancel_removes_only_its_own_temp`), and a 16 MB disk too small for `cyanoneg_shape` and `oversized_jpeg_…`'s TIFF.

## Decisions made during the build that differ from or settle the plan text

1. **`LeftIncomplete` carries whether the file was emptied** (Task 1). The plan's interface sketch has `LeftIncomplete(PathBuf)`, but its text asks for two messages (empty or incomplete). It is `LeftIncomplete { dest: PathBuf, emptied: bool }`.
2. **A confirmed file gone by the time the export starts is not asked about again** (Task 1). The plan says `Confirmed(s)` with a file that isn't `s` is `ConfirmAgain`; with nothing there at all, the export goes ahead as a new name, as the commit step already did when the agreed file had gone, and as the top-bar recheck does for a freed name. Test: `a_confirmed_file_gone_while_waiting_is_simply_not_there_to_replace`. Something arriving later is still never replaced (`put_in_place` is no-replace).
3. **`Job::CheckDestination` also carries the photo's scan, level 0 only** (Task 1). `destination_now` needs the scan's identity to refuse it; the worker has no photo of its own. It is the shared level 0 (no copy) and is dropped before the answer is sent.
4. **Exports asked about again are held by the session, one question shown at a time, only while their photo is open** (Task 1, revised after the code-quality review). Each keeps the document as it was, the settings and the destination, but no scan or renderer, so it holds no image memory. When the open photo changes (another opened, the same file reloaded, or the photo let go for memory), its questions are dropped and the top bar says "{name} wasn't exported: the photo was closed before you answered." *Cancel* (and the export *Cancel*, which also drops them: "{name} wasn't exported: exports were cancelled.") likewise. After *Replace*'s check the export is made again from the open photo and goes through the queue's usual rules (one opening at a time, at most eight waiting). A question doesn't count as a running export when the app closes: closing drops it, and nothing was written.
5. **The recheck says when there is no room to keep the old file** (Task 1), with the `TooManyKept` sentence, instead of starting an export that would fail at the end.
6. **`destination_now` checks folders first** (Task 1). On the Mac a folder opens like a file and has a stamp, so without this it would have been offered as replaceable.
7. **Two top-bar wordings** (`session::ask_again_text`, after the code-quality review): a file agreed to that changed, "{name} changed since you chose to replace it. Replace it now?"; a name that was free and is now taken, "A file called {name} appeared before the export started. Replace it?"
9. **The export window belongs to one opening of the photo** (code-quality review). It closes when the open photo's `PhotoId` changes, not only its path: after a reload the answer to its check is dropped, and it would otherwise wait on "Checking…" for ever (`the_export_window_belongs_to_one_opening_of_the_photo`). Closing the window wins over a worker answer arriving in the same frame (`app::window_choice`).
10. **`TempFile::commit` asserts (in debug builds) that nothing was set aside when a copy left a file**: a copy runs only where a move can't, and there setting aside has already refused with `CantReplaceHere`.
8. **Tests** (Task 1). Every named test is in, each seen failing first. Two more: `a_confirmed_file_gone_while_waiting_is_simply_not_there_to_replace` (decision 2) and `a_full_set_of_kept_copies_is_said_before_exporting` (the window's S2-F3 message). `concurrent_exports_to_one_destination` now expects exactly one export in place and the other refused, either at the start (`ConfirmAgain`) or at the end (`DestinationChanged`); before, both could succeed in turn. Both threads are given the same `Destination::Absent`, worked out once before they start. The test harness's `World` now keeps the session's effects, and `JobControl` has a sixth kind (`CheckDestination`). The `PE_SMALL_DISK` test prints the export's message. After the code-quality review: `the_question_says_whether_a_file_was_agreed_to`, `a_question_is_dropped_with_its_level0_when_the_photo_changes` (the memory ledger goes back down), `replace_after_the_photo_changed_exports_nothing_and_says_so`, `cancelling_exports_drops_the_question_too`, `the_export_window_belongs_to_one_opening_of_the_photo`, and in `app.rs` `closing_the_export_window_wins_over_an_answer_arriving`, each seen failing first.

## Open items

- **Stage 2 conditions from the stage 1 sign-off.** S2-F1, S2-F2 and S2-F3: built in Task 1, waiting for review and the PC run. R6-M1's remainder (the silent sRGB fallback and the tile that fails every time): Task 2.
- **The UI thread does no pixel work and no file I/O.** Task 1 moved the export window's three exceptions (`create_dir_all`, `is_the_scan`'s `canonicalize`, `dest.exists()`) to the worker. Two named exceptions stay for this stage, as the plan says:
  - the export window's preset list and *Save as preset* (`export/presets.rs`);
  - the thumbnail strip's folder listing (`strip/ui.rs`).
  Nothing new is to be added to this list: stage 2's preset files, samples and histogram all run on the worker.
- **No new delete anywhere in stage 2.** The thumbnail cache trim waits for a later stage (S2-B2).
- **CI** runs only when asked, and only on Windows (stage 1 handover, Open items).

## House rules for documents and conversation

- Explain in plain language, short replies, one step at a time. The owner is not an engineer.
- Every technical or review document gets a plain-English companion (`…-PLAIN.md`).
- In documents the engineer is called **Billy**. The first plan review is "in-house"; the outside reviews are "independent".
- Pushing needs Ste's go-ahead; merging into `main` needs his say-so after he accepts the stage.
