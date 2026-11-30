# PhotoEditor — Stage 3 engine milestone, plain English

30 November 2026

## Executive Summary

**9/10. I recommend starting Task 10, with two fixes made before its panel is accepted.** The main engine work is in good shape. This is a solid basis for building the controls; it is not final sign-off of the whole Stage 3.

I reran the unchanged project: **1,282 tests passed, none failed**. I also ran the main conversion, Auto, geometry and image-baseline tests in release mode: **96 passed, none failed**. Some timing tests remain deliberately ignored. I tested your 35 mm RAW separately, without changing the photograph or its edits file.

The Mac/laptop milestone results support moving forward. Stage 1 and Stage 2 remain accepted. The real-film comparison, finished controls and final Stage 3 checks still belong to the later tasks already planned.

## Blockers / Critical Risks

I found no critical data-loss, security or crash problem requiring the whole build to stop. Two functional issues need fixing as Task 10 is built:

1. **Pressing Auto on special film does not currently do what was agreed.** Souped, Redscale and Cross-processed should skip automatic colour alignment when first opened. But if you deliberately press Auto, alignment should run. The current command still skips it for all three. The engineers need to distinguish opening automatically from your explicit button press.
2. **An estimated base loses its warning when reused through a roll setting.** Copying an estimate into another frame does not make it measured. My tests show the app changes its source to “Roll” and removes the estimated-base badge. Keep the uncertainty alongside the reused numbers, including after saving and reopening.

Both have reproduced examples and concrete fixes in the technical report. They do not call for redesigning the engine.

## Moderate Improvements

**The known bare-light ambiguity needs an honest confidence indication.** With no real border visible, Auto can mistake a bare scanner margin for film. The engineers disclosed this as decision 209. There is no perfect mathematical solution when two inputs look the same, so a reasonable starting estimate is acceptable. It should remain identified as inferred, especially before you save it for a whole roll.

**The generated performance files are missing infrared.** They contain the colour channels, but not the extra full-size infrared image present in genuine HDRi files. That makes them useful conversion tests, but smaller loading/memory tests than their “64 Bit HDRi” label suggests. Keep their results, label them accurately, and add proper infrared fixtures before final performance acceptance. The current memory figures suggest room to spare; they do not prove the missing workload has passed.

### My answers to the six questions

**1. The Mac's 30 updates a second.** Keep 30 as the target. For some views, 30 is also the maximum allowed by the current screen-upload rules at 60 Hz. I would not spend more time changing that rule now. I recommend accepting the reported 28.6–29.0 with the heavy tone settings for this milestone, as an explicit Stage 3 exception for you to accept. Keep the exact result recorded rather than quietly lowering the general target.

**2. Decision 209, bare light mistaken for border.** A disclosed, uncertain starting guess is acceptable. Passing it on to a whole roll as if it were a confirmed film measurement needs the confidence protection described above.

**3. The revised freeze test.** Yes, the new guard is sensible. It fails if no tile finishes for 30 seconds, while still requiring every tile and every conversion step to finish. A slower but steadily working laptop can pass; a stuck conversion still fails.

**4. Your thin top border.** I measured it. Auto finds a nine-line band at its chosen reduced level, and that band passes the width and shape checks. It rejects it because it is the only candidate and there is no supporting evidence elsewhere. **It is not simply too thin.** Lowering the minimum width would not address this case. The planned film-base picker, or a measured base from the same roll, is the useful fallback when only one edge is available.

**5. The laptop's speed.** On the supplied results, it is acceptable for continuing: 18.8 updates a second is above the 15 target. The occasional longer plan build does not by itself establish a visible problem. Keep those peaks recorded, and repeat the loading/memory measurements with real infrared data before final sign-off.

**6. A manually marked RAW file.** Keep your explicit override. Make the warning distinguish an unrecognized linear RAW scan from one merely not marked “negative”. A recognized linear SilverFast RAW should not receive a misleading non-linear-data warning. This is a small message refinement, not a reason to stop the milestone.

### The next useful step

Build Task 10 while correcting the two command/provenance issues. Settle how uncertain film-base detection will be shown before completing *Use for this roll*. Continue with the planned eyedroppers, hand trim, presets and before/after work. Those integrated controls should be the next review checkpoint.

The full engineer report includes file/line references, reproducible tests and the exact acceptance changes. No further general planning round is needed first.

## What Looks Good

The precision work, common rendering path and protection of your saved edits are implemented properly. The screen, export, preview, histogram and sampling tools share the conversion engine. Existing reference images remain unchanged.

The handling of late Auto results is much stronger: an old answer cannot replace a newer document or unlock the wrong request. Read-only files and failed rebuilds have explicit handling. Your manual trim and long-strip workflow remain in scope.

The remaining issues are focused and fixable. The engineers can build the panel on this foundation while closing them.
