# Response to the final pre-build review (round 3)

**Date:** 12 November 2026
**Review:** `PhotoEditor-final-pre-build-review-round-3.md`
**Plan revised:** `docs/superpowers/plans/2026-11-11-stage-1-foundation.md`

## Summary

All three findings are accepted. Each was checked against the plan text and each is real. They are folded into the plan and marked *(R3-B1)*, *(R3-B2)*, *(R3-M1)*; the plan has a new section, "Coverage of the round 3 review".

The build recommendation (conditional go for the first headless milestone) is taken as given. Building starts now, with these three in the milestone. No further paper review is requested: the next thing to review is working milestone code and recorded results on Windows and macOS, as the review asks.

R3-B1 is in the `KeepAside` text written after the third in-house pass, the part the round 2 response said had only been read by its author.

## Findings

### R3-B1. `KeepAside` could remove the only backup recognised by normal recovery — accepted

The failure sequence is correct. The plan's own description of the state after a failure ("the abandoned edits still load from `<path>` itself") was false when the main file was the damaged one.

**Change (Task 12, `save` step 2).** `<path>.bak` is never moved, renamed or deleted by `KeepAside`, whatever its lineage. A valid backup of an abandoned lineage is **copied** to `<kept copy>.bak` (`create_new`, flush, sync; an identical existing copy is reused), and the original stays where it is. It is replaced only by the ordinary backup steps (3 and 4) of a later save, which run only once a valid main file of the new lineage exists. The state after a failure in step 2 is now simply "both files exactly as before".

One consequence, stated in the plan: for one save after *Start again*, `<path>.bak` holds the abandoned lineage. If the new main file were damaged in that window, `load` would recover the abandoned edits, which then go through the same scan check as any others.

**Tests.** `start_again_over_a_damaged_file_stays_recoverable` is the review's sequence: faults after the backup has been copied aside and at `ReplaceMain`, plain `load(path)` after each, repeated to show copies are not multiplied. `fault_at_every_step_never_loses_the_last_good_copy` gains a fifth starting state (damaged main, valid backup of another lineage). `other_lineage_is_kept_aside_once` and `retried_save_does_not_multiply_copies` are updated.

### R3-B2. Acknowledgements did not identify the sidecar that was written — accepted

Correct: `acknowledge` was required to update `last_saved` but was given nothing to update it from.

**Change (Task 14).** The review's first option is taken. `Saved` gains `written: Arc<Sidecar>`: the exact sidecar now on disk, including the baseline fields the writer added. `acknowledge` sets `last_saved`, `saved_to` and `saved_revision` together from the ack, never reads the working document, and ignores an older ack entirely (so the saved location and baseline cannot regress either). `discard_unsaved` rebuilds versions, names, the current version, export details and histories from `last_saved` alone. No submission-to-snapshot map is kept anywhere.

**Tests.** `discard_after_an_overlapping_save_restores_what_was_written` (a `Session` test, the review's sequence, compared against `pe_sidecar::load` of the file on disk) and `older_ack_changes_nothing`.

### R3-M1. The one-strip allowance was per reader — accepted

Correct: one load and two thumbnail jobs could hold three decoded strips.

**Change (Task 4, with Tasks 6 and 15).** `pe-io` has one process-wide strip gate. A reader must hold its permit before allocating a decoded LZW strip larger than 16 MiB, and keeps it for as long as it holds that buffer (until the reader is dropped or the cached strip is replaced by a small one). If the permit is taken the read returns `IoError::Busy` at once and allocates nothing; `pe-io` never waits. `load_scan` retries every 50 ms and honours cancellation; a thumbnail job returns `Thumb::Busy`, is not cached, and is tried again later. The process total is therefore one large strip plus at most three small ones (48 MiB).

The gate is built with Task 4, so it exists before any thumbnail work, which is earlier than the review requires.

**Tests.** `one_large_lzw_strip_at_a_time` (three readers held after decoding; the refused readers allocate under 1 MiB; release on drop and on a failed decode), `small_strips_need_no_permit`, `load_waits_for_the_strip_gate` (including cancellation), `busy_thumbnail_is_retried_not_failed` (including a path dropped from the wanted list while busy).

## Build and review gate

Adopted as written:

1. The headless foundation starts now, with R3-B1 and R3-B2 and their tests in the sidecar writer and the `Session` milestone.
2. The milestone is accepted only when its real-file tests pass on Windows and macOS, with the first-save and reopen timings recorded in `2026-11-11-stage-1-results.md`.
3. The working milestone and its results are reviewed before the tiled viewer is started. The full memory and performance targets are then verified on the 8 GB laptop.

## Not yet verified

These three changes are, like the rest, text. They have been read by their author only. They will be judged by the tests named above.
