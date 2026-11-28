# PhotoEditor — Stage 3 plan recheck, plain English

28 November 2026

## Executive Summary

**9/10, up from 8/10. Building can start.** The revised plan is much stronger and resolves the main architectural problems from the first review. There are a few precise corrections to make as the engineers reach the affected tasks. They fit inside the current plan and do not call for another redesign.

This is approval to proceed with the staged build as a review recommendation. It is not sign-off of the finished Stage 3. Stage 1 and Stage 2 remain accepted, including the agreed Mac speed exception.

I checked that the submitted code matches the earlier accepted review snapshot: all 196 compared crate/build files are identical. I also tested the revised mathematical recipe independently and used the existing image helpers for the dust/resizing check. I have not claimed results from Stage 3 code that has not been written.

## Blockers / Critical Risks

**I found no remaining critical issue that requires the whole build to stop.** Three details need correcting before their particular tasks are implemented:

1. **White must really be reachable — Task 2.** The plan now limits the white point correctly in principle, but its rounding allowance can still accept a white point just beyond what the scan can produce. In a concrete example, the brightest possible result is about 99.82% of white. Check this physical limit precisely, rather than using the rounded comparison intended for reading saved settings.
2. **Bare scanner light must not be mistaken for film — Task 7.** A bright open holder can become the detector's starting reference. Its current rule then cannot recognise that holder as bare light and can save the wrong film base. The engineers should find a credible film region before choosing that reference, and test the example in the technical report. This matters for special film and for reusing a base across a roll.
3. **An old answer must not unlock a newer request — Task 8.** If you switch away and back while Auto is working, there may be an old answer and a new request. Dropping the old answer must leave the new request's waiting state intact. Only a request's own completion should end its wait.

These are small, specific changes to the plan's contracts, rather than reasons to abandon its approach. The technical report supplies file/component references, exact examples and the tests needed.

## Moderate Improvements

Two further details will save wasted work:

- **Keep the Mac speed cache useful across several tiles.** Changing to another tile should select another stored tile, rather than emptying the entire cache. Empty it when the picture/settings feeding Levels change. Keep the agreed time limit on this speed investigation.
- **Allow for JPEG compression in the dust test.** The new highlight limit solves the enormous bright-speck problem in the previous maths. The revised resizing example passes. However, JPEG itself can spread a local change across a small block, so the test must account for that instead of demanding that every surrounding pixel remain identical.

**The next useful step is to make these task-level amendments and start building.** Begin with the time-boxed Mac profiling work. Preserve the existing-output baselines before rendering changes. Get the matching SilverFast and RAW scans to the engineers early so they can guide the default look.

The next independent review should be **the working engine milestone at the end of Task 9**: a negative opening as a positive, conversion and Auto tests, results from both machines, real opening/drag measurements and memory use for a frame and a long strip. I am not asking for another full planning round first.

Closing these remaining details could bring the **plan** to 10/10. A 10/10 production assessment needs evidence from the implemented software and your real scans.

## What Looks Good

The revised plan now protects your existing edits, keeps enough numerical precision and prevents a background conversion from replacing newer choices. The screen, export, saved preview, histogram and sampling tools share the conversion path. That should make discrepancies easier to prevent and diagnose.

The new curve keeps the middle steady when contrast changes and rolls off extreme highlights. Across more than 2.6 million independently evaluated scanner-code/settings cases, its tested bounds and direction were correct. The dust-speck example through the existing resizer is now controlled.

Your framing decisions are reflected properly: **Auto does colour only; you trim by hand.** Three-frame 120 strips and six-frame 35 mm scans are in scope. Tests include partial borders, overlapping exposures, long-strip memory and special film.

All 15 earlier choices are recorded in the revised plan, alongside the three new ones. I support the final choices: one Temperature/Tint pair, separate stock/base presets, compatible roll settings chosen deliberately, an identified estimate when there is no measured base, preserved old tone edits, saved initial conversion results and compatible old-format tone presets. The complete C1–C18 check is in the technical report.

The engineers have a credible plan to build from. The remaining work is to correct the few task details, implement it and demonstrate the result at the planned milestone.
