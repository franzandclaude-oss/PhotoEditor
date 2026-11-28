# Response to the stage 2 plan re-check

**Date:** 14 November 2026
**Check answered:** `PhotoEditor-stage-2-plan-recheck.md` (snapshot `a5f57cc`): 8/10, **accept with conditions**. Building may start with Tasks 1–3, with three amendments recorded before the tasks that depend on them.
**Plan amended:** `docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md`. Each change is marked with its ID. No code changed.

Ste accepted the plan on 14 November and said to start building.

## Dispositions

All three conditions are accepted. Each was checked first:
- **S2-B1-R1:** the counterexample was reproduced independently. The linear pixel is an exact f32. Its exact encoding is 0.06666667149454533, the f32 black is 0.06666667014360428, and the result is 0.1303692411.
- **S2-M2-R1:** confirmed against Task 2's "not retried in its generation" and Task 9's "every visible tile presented".
- **S2-M3-R1:** confirmed against Task 12's lifetime rule, which ended every `ToolUse` on release.

| ID | What the plan now does | Where |
|---|---|---|
| **S2-B1-R1** P2 | **The encode before Levels and Curves is exact, in f64**, and carried in f64 through the per-channel part. Rounding therefore can't move a pixel across a black point; the table encode is used only when Levels and Curves don't count. The acceptance rule is now **forward, on the output**: within half a 16-bit step (plus 1e-6 for the f32 arithmetic afterwards) of exact encode plus the independent f64 reference, at every tested pixel. One 8-bit step is the absolute ceiling near a black point, and the measured worst case goes in the handover. The backward-error rule is kept only as an explanation. New test `levels_near_a_black_point_is_accurate_forward` covers: your case; black points on and off the 0–255 grid; every f32 linear input whose exact encoding is within 1e-6 either side; channel alone, master alone, and composed with the channel output either side of master's black; gamma 9.99 and 2. The extra power per channel is counted in the stage's share reported by Task 9's bench. Identity hashes are unaffected, since identity skips the stage | Task 4 (`encode_f64`, `decode_f64`, two tests); Task 7 (order step 2, Speed, the accuracy rules, the new test); Review Focus 12 |
| **S2-M2-R1** P2 | **Resolved** is now separate from **presented**. A generation is resolved when every visible tile is presented or has failed in that generation. The next generation starts on resolved, so a failed tile never holds up the next edit, and the new generation retries it. Release, Undo and the at-once changes therefore start the latest document straight away when a tile has failed. The readout counts presented generations (none failed) as drawn, and counts resolved-with-failure on its own line. New tests: `a_failed_tile_does_not_hold_up_the_next_edit` (permanent failure, a newer document waiting, N+1 starts and is presented once the hook stops failing, one attempt per generation, the message shown); `release_and_undo_with_a_failed_tile_start_the_latest_document`; `a_failed_redraw_is_not_counted_as_drawn`. The no-abandonment tests stay | Task 9 (pacing, readout, Step 1); Review Focus 16 |
| **S2-M3-R1** P2 | **Lifetime is purpose-specific.** An eyedropper `ToolUse` lasts from choosing the tool until Esc, another tool, Undo/Redo or a switch. A click is complete at the press, and its reply may come after the release. A curve point's lasts from press to release; a reply after the release is dropped. The marker's follows hover, the open Curves panel and the picked channel, and a mouse release doesn't touch it. New tests: `a_levels_eyedropper_click_completes_after_release` and `a_curves_eyedropper_click_completes_after_release` (exactly one edit each). `a_sample_after_esc_makes_no_edit` now runs as a complete click, then Esc, then the reply. `a_curve_press_released_before_its_sample_adds_nothing` stays, so the two release cases have different outcomes on purpose | Task 12 (`ToolUse` lifetime, late-reply rule, tests); Task 14 (tests); Global Constraints; Review Focus 15 |

## Next

Building starts with Tasks 1–3, then on to the Levels milestone at the end of Task 12. That is your next review point, with test results and speed readings from both machines.
