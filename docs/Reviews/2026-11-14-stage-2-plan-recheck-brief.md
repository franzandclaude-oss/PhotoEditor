# PhotoEditor: focused check of the revised stage 2 plan (brief)

**Snapshot:** `PhotoEditor-stage-2-plan-recheck.zip`. The archive comment gives the commit on branch `stage-2-tone-colour`. The code is byte for byte your review snapshot `38c2792` (and stage 1 as accepted, `1266056`); you can compare `crates/` with that archive, as you did before. Only documents have changed.

**What this is:** the focused check you asked for in `PhotoEditor-stage-2-plan-review.md` ("return the revised plan and dispositions against these IDs").

## What to check

`docs/Reviews/2026-11-14-response-to-stage-2-plan-review.md` gives a disposition for each of S2-B1, S2-B2 and S2-M1–M5, with the plan locations. Each change is marked in the plan by its ID. A diff against the copy in your handoff's `reviewed-plan/` folder shows every change.

Please check, for each ID, whether the revision meets the fix and the completion checks you set. The points we'd most like your judgement on:

1. **S2-B1.** We chose exact per-pixel evaluation (f64 per channel, at most two powers and two cubics), not a segmented or adaptive table. Please check:
   - whether the two accuracy rules in Task 7 are sound, in particular the end-to-end backward-error rule near a black point at high gamma;
   - whether the new tests would catch a table, or an f32 shortcut, where it matters;
   - whether the speed risk is adequately exposed by Task 9's bench before panels are built.
2. **S2-B2.** The trim is deferred, by Ste's choice. Please confirm nothing in stage 2 now deletes outside export's own temporary file.
3. **S2-M2.** Please check the pacing rule ("never abandon a started generation; coarser level for the waiting document after 150 ms") against the worker and viewer as they are, and whether its tests cover the liveness cases you named.
4. **S2-M3–M5.** Please check that `ToolUse`, `seq` and the captured channel close the same-document cases; that the before-document key is right; and that the fast display path's within-one-step contract and its tests are acceptable.

## Already known: please don't report these again

Everything listed under "Already known" in `2026-11-14-stage-2-plan-review-brief.md` still stands. In addition, the thumbnail cache trim is deferred (Ste, 14 November) and stays a stage 1 open item.

## What we'd like back

A score, a decision on whether building can start, and any remaining findings in the same format as before.
