# PhotoEditor — Stage 2 plan review, plain English

**14 November 2026 — snapshot `38c2792`**

## Executive Summary

**The plan scores 7/10. I recommend a revision before signing off the full Stage 2 build. Stage 1 stays accepted at 8/10.**

The overall direction is good: Levels comes first, speed is measured early, old edits are protected, and all four conditions from Stage 1 are included.

I found two blockers and five further corrections. These concern the proposed plan; Stage 2 has not been built yet.

## Blockers / Critical Risks

1. **The proposed shortcut for calculating tone is not accurate enough at valid settings.** In one high-gamma example, its error is about 48 times the permitted amount. Making the same table bigger would require an impractical amount of memory. The engineers need a different, bounded calculation method.
2. **Automatic thumbnail cleanup needs a stronger boundary.** A redirected parent folder can pass the proposed checks and lead cleanup outside the intended cache. Strengthen the design or postpone automatic cleanup.

## Moderate Improvements

The revision should also:

- avoid unstable colour calculations around black and unusual working colours;
- keep a slow redraw alive long enough to reach the screen;
- cancel delayed eyedropper/curve samples when you cancel or change tools;
- keep the “before” image cached while you adjust only tone;
- reconcile exact screen/export tests with the optional faster screen approximation.

The engineering report gives exact task/line references, fixes and completion tests for each.

## What Looks Good

Existing edits-file migration, original-file protection, bounded preset/curve reading and the Levels-first milestone are well covered. The plan clearly retains your performance targets and checks both computers.

**Next useful step:** ask the engineers to return a revised plan addressing these seven findings. This needs a document revision first. No new Stage 1 repair is requested.

The handoff includes the calculations and checks supporting the findings. They are plan checks, not a claim that Stage 2 application tests have run.
