# PhotoEditor — Stage 2 loose ends, plain-English review

**27 November 2026**

## Executive Summary

**Score: 9/10. Strong progress, with one small repair and the final checks needed before merge.**

The four problems from the earlier acceptance review can now be closed for Windows as well as Mac, based on the supplied PC results and my Mac verification. Your PC acceptance run is also recorded as complete.

The old request for another Stage 1 Tasks 5/6 review can be removed: that review already happened in round 5. My earlier report carried forward an outdated note.

My full Mac run passed **1,081 existing tests**, including your **21 scans**. A separate release run passed **110 engine tests**, including the reference images, real scans and colour-accuracy checks. The original scans and reference files remain unchanged.

## Blockers / Critical Risks

**No new critical risk was found in the reviewed changes.** The new file-handling protections are sensible and their tests pass.

There is one additional moderate issue to repair before merging. The final PC run and the unfinished Drive checks are also still required for the final decision.

## Moderate Improvements

**S2-L1 — an unusual export-preset file can stop preset operations from finishing.**

Export presets use a different reader from saved editing settings. That reader can wait indefinitely on a special communication file with a `.json` name. The window stays responsive, but later preset lists and saves wait behind it.

I reproduced this with a test that safely stops after three seconds. A small change makes it refuse that file promptly; the test then passes, along with all 31 existing export tests. The engineer pack includes the test, candidate repair and evidence. This does not reopen the four earlier findings.

**Speed is much better, but not yet 10/10 against the original targets.** The reported PC benchmark improved from 13.6 to 18.6 updates a second, exceeding its target of 15. The Mac's difficult `Lots.tif` case is now 29.0–29.4 against 30. Its other reported difficult case is over target. The faster colour calculations pass the release accuracy checks comfortably.

**Next useful step:** fix S2-L1, run the final PC checks on that version, and finish the Drive return test on Mac. The returned black-and-white picture should show the PC's gamma setting of **1.50**. The handover also says an incomplete transfer has not yet been tested; record how that is handled safely.

The original one-off PC remembered-settings timeout now has better retry handling and useful error logging. Its original cause has not been established, so it should remain visible if it recurs.

## What Looks Good

The app is safer about the files it owns, the thumbnail cache stops growing on every save, and folder listing and export-preset work run in the background. The rendering improvements preserve the shared screen/export calculations and stay within the tested image-accuracy allowance.

Stage 2 is close to final acceptance. A 10/10 assessment still needs the remaining repair and verification evidence, plus the last speed target being met.
