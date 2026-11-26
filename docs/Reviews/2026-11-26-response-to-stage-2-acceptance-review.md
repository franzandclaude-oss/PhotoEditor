# Response to the stage 2 acceptance review

**Date:** 26 November 2026
**Review answered:** `PhotoEditor-stage-2-acceptance-review.md` (snapshot `f21502d`, implementation `bbcb435`): 8/10, **accept with conditions**. S2-A1, S2-A2, S2-A3 and S2-A4 before the merge. S2-I1, S2-I2 and S2-I3 closed.
**Fixed on:** `stage-2-tone-colour`, `cded503` and `62ac0a0` (handover, decisions 173 to 175).

## Dispositions

All four findings are accepted. The review's regressions and its test hooks were added to the code as given, and first run against the head of the branch (`4e1b22f`). The head already had the Mac stage review's fixes, made after the reviewed snapshot. Two of the review's tests already passed there: **S2-A2** (fixed as the Mac's B-1, `7ea9489`) and **S2-A4** (the Mac's C-1, `00e46f5`). The other two failed as the review describes: the TIFF went from **332 bytes to 0**, and the Curves black pick missed black.

| ID | What changed | Tests |
|---|---|---|
| **S2-A1** P1 | **A preset save works on its temporary file only through the handle it made.** `save_inner` keeps the handle from `new_temp` (now opened to read and write) to the end. It no longer drops the handle before the move, and nothing reopens the temporary file's name. If the move is refused, the file is emptied through that handle. If the disk can't move without replacing, the copy rewinds that handle and copies from it (new engine function `copy_reader_into_new`; `copy_into_new` now calls it). The messages and the `Left` outcomes are unchanged. A failed rewind counts as nothing made at the name. The only step still done by name is the move itself, which opens nothing. If another file has been put at the temporary name by then, that file is moved to the preset name, and nothing is emptied or deleted. | The review's `failed_preset_install_never_empties_a_file_substituted_at_its_temp_path` (Unix: a link at the temporary name). `tests/preset_temp_ownership.rs`, on both systems: a refused move with an ordinary file swapped in leaves that file whole, empties the save's own file, and says the name is in use; a copy reads the save's own file, not one swapped in. Unix only: a copy never follows a link put at the name. All three failed on the old by-name code. |
| **S2-A2** P2 | **Already fixed by B-1 (`7ea9489`):** the file is opened without waiting, the opened handle is checked to be an ordinary file, and the read stops at 64 KB. **Added, as the review asks:** a link is refused, not followed (`O_NOFOLLOW`), because the listing follows none. The engine's new `open_without_waiting_or_following` sits beside `open_without_waiting`; the export checker keeps its own link rule. On Windows, `File::open` and the handle check as before. | The review's `listing_does_not_wait_if_an_inventoried_file_becomes_a_pipe` (Unix, bounded child), passing before this change. New `reading_a_preset_never_follows_a_link` (Unix). |
| **S2-A3** P2 | **The Curves black and white eyedroppers set their point from the exact input, rounded towards the clip** (as Levels' do, S2-I2). `ToneTrace` now carries `curves_in_exact` (f64): the value the exact render path gives Curves (Levels' exact input, through Levels where Levels counts). It is worked out the same way whether or not Curves counts yet, so a pick that turns Curves on is covered. Black rounds up to the next f32, white rounds down. There is no snap to 1 near the top, unlike Levels, because a curve can be steeper than any gamma. Grey is unchanged. The gap and validity rules are unchanged. | The review's `curves_black_eyedropper_clips_its_sample_with_a_steep_master`. New `tests/curves_eyedropper_precision.rs`: black and white, colour and grey scans, steep or unchanged Curves, Levels gamma 1, 3 and 0.3, with balance, saturation alone or neither, about 90 values near each end plus the f32s just below 1. Both roundings are checked to occur. Every pick comes out exactly 0 or exactly 1. Both tests failed with the old rounded sample. |
| **S2-A4** P2 | **Already fixed as the Mac's C-1 (`00e46f5`, decision 167):** the *Input* and *Output* fields sit under an id made of the channel and the selected point. Text that was typed and not committed is dropped when another point is selected. Enter and leaving the field commit as before; one commit is one Undo step (decision 115's tests). | The review's `a_typed_output_is_not_put_on_the_next_point_clicked` passes, as does decision 167's test. |

## Checks

- **Mac:** fmt, clippy and licences pass. `cargo test --workspace`: **1029 passed, 0 failed, 9 ignored**. That is 1019 plus ten new tests; the extra ignored one is the review's pipe child helper. In release, golden **9 of 9** and samples pass, and the golden files are unchanged.
- **Windows:** expected, worked out but not run, **1016 passed, 0 failed, 4 ignored**. That is 1010 plus the six new tests that run on both systems. This is also the Windows check S2-A1 asks for: the move with the save's handle still open, and the forced-copy paths (PC step 28).
- **Pictures:** nothing drawn or exported changes. Only an eyedropper pick sets a slightly different point.
- **An independent in-house check of `cded503`** (read only) found nothing blocking, and its tidy-ups are in `62ac0a0`. It also confirmed that the new Curves tests fail with the old rounding.

## On the other points

- **The Mac review's C-4 wording.** Agreed: the error was not "far under a 16-bit step". S2-A3 replaces it.
- **The Mac's C-2, C-3 and B-2** were fixed before this review arrived (decisions 168, 169 and 171).
- **The pipe test in the Mac review's appendix.** The version in the repository (`tests/preset_pipe.rs`) lets its thread go with a read-and-write open, which never waits.
- **Before the merge (Ste), both settled on 26 November.** His own run on the PC: done, passed. The independent read of stage 1 Tasks 5 and 6: already done. Round 5 (13 November, `e2d902d`) had both in its brief and its scope, and found R5-M1 and R5-M2 there, both fixed and closed by the round 5 response check. The note that the read was still owed had not been updated since, and was carried into later documents, including the Mac's stage 2 review (P3). It is now closed, and nothing is carried into stage 3.

## Next

PC step 28. Then the four closures go back to the reviewer for checking, with the PC's stage review, before Ste's merge decision.
