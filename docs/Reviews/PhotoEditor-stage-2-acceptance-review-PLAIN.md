# PhotoEditor — Stage 2 acceptance, plain English

**25 November 2026**

## Executive Summary

**Score: 8/10. Accept with conditions: fix four issues before merging Stage 2.**

The editing tools are in good shape. All **1,010 existing tests passed** on this Mac, including the checks against your **21 local scans**. The three issues from the milestone review are fixed and can be closed.

There are two problems in saved settings and two in the Curves controls. The Mac review adds the fourth issue, which I independently reproduced. The settings problems need another change in the settings folder to happen at just the wrong moment; ordinary saves work.

## Blockers / Critical Risks

**S2-A1 — a failed settings save can empty another file.** The app tidies up by reopening a temporary filename. If that name has been redirected to another file meanwhile, it can empty that other file instead.

I reproduced this with a small generated TIFF: **332 bytes became zero**. Your photographs were not changed. Keeping hold of the actual temporary file fixes this reproduction.

**This must be fixed before merge.**

## Moderate Improvements

**S2-A2 — reading the settings list can get stuck.** If an ordinary settings file becomes a special communication file before it is read, the reader waits indefinitely. It should refuse the changed file promptly.

Fix this before merge too.

**S2-A3 — the Curves black eyedropper can miss black with steep curves.** The reproduced error is small in an 8-bit picture, but about 95 of the 65,535 brightness steps at 16-bit precision. This exceeds the bound suggested in the review brief. Preserve the precise sample and round it towards black, as the Levels fix already does.

**S2-A4 — a number typed for one curve point can change another.** With two points initially at the same output, type 200 for point A, then click point B without pressing Enter: B changes to 200 instead. This is the Mac review's main finding, now independently confirmed. Fix before merge.

The engineer pack contains reproducing tests and concrete fixes for all four issues. I agree with the Mac review on the new point-selection bug and the settings-list hang. Its small-error assumption for the Curves eyedropper is disproved by the numerical check above.

The slower redraws you already accepted remain recorded, with their original targets. I have not raised them again as a new blocker.

## What Looks Good

Curves, Undo, delayed replies, the colour controls and before-and-after have strong coverage. The old reference images are unchanged, and the earlier export protections still pass. The Photoshop comparison method is useful; its reported results were not independently repeated here.

**Next useful step:** Billy makes the two settings fixes, the Curves precision fix and the typed-point fix, runs the supplied checks and the usual Mac/PC checks, and brings back the four closures with the PC stage review and a record of how the final acceptance check was satisfied. The Mac review is now included. You can then make the final Stage 2 merge decision.
