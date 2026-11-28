# PhotoEditor: focused check of the revised stage 3 plan (brief)

**Snapshot:** `PhotoEditor-stage-3-plan-recheck.zip`. The archive comment gives the commit on branch `stage-3-negative-conversion`. The code is byte for byte your review snapshot `eb838da` (stage 2 as accepted and merged); only documents have changed.

**What this is:** the focused check you asked for in `PhotoEditor-stage-3-plan-review.md` ("return the amended plan for focused review").

## What to read

- `docs/Reviews/2026-11-28-response-to-stage-3-plan-review.md`: what the plan now does for each of S3-P1 to S3-P8, your moderate items and C1 to C15, with plan locations.
- `docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md` (and PLAIN). Each change is marked by the IDs it answers, yours and the in-house review's (`docs/Reviews/2026-11-28-in-house-review-stage-3-plan.md`). A diff against the copy in your handoff's `inputs/` folder shows every change.
- Design section 7, amended 28 November (the trim).

## Two decisions Ste made after your review

1. **Auto does colour only; the trim is set by hand** (Ste trims by hand in SilverFast today; his double exposures and extended 120 frames often have border on the long edges only and picture running off the ends). Auto still finds the border internally, for the base and to keep the border out of its statistics.
2. **Long scans are in scope:** up to a strip of three 6 × 6 frames, or six 35 mm frames.

Ste also decided C1 to C15 (taking the reviews' recommendations) and three new calls, C16 to C18.

## The points we'd most like your judgement on

1. **S3-P1.** f64 tables at exactly the cached f32 values, the matrix in f64, one rounding at the conversion's output. Is the composed test (your codes and Levels case, plus 10,000 triples) the contract you had in mind?
2. **S3-P2 and S3-P8.** The new curve (Task 4): contrast about the middle density applied before the curve, a fixed toe, a shoulder from exactly `u = 1`, the claimed bound `(−0.0102, 2) × 2^exposure`, and `reachable_density` limiting the white point. Please re-run your probes against it.
3. **S3-P4.** Edits wait while Auto works, rather than a field-level merge. Are the exits (answer, failure, dropped answer, Discard, Start again, each version) complete?
4. **S3-P5.** Lifetime by key (one key of everything before Levels, dropped whole on change) rather than by drag.
5. **Colour-only Auto on strips** (Task 7): the border and holder found internally, the level chosen by the short side, and the generated negatives with overlapping exposures.

## Already known: please don't report these again

- Stage 1 and 2 acceptance work is settled; the Mac speed exception stands (Task 1 is time-boxed).
- Windows, real-film conversion and stage 3 speed are untested: no stage 3 code exists yet.
- The benchmark pair, a 120 RAW strip, a B&W RAW, a souped RAW and a cross-processed scan are still to come from Ste (Tasks 15 to 17 wait for them).

## What we'd like back

A score, a decision on whether building can start, and any remaining findings in the same format as before.
