# PhotoEditor — Stage 2 final submission, plain-English review

**28 November 2026**

## Executive Summary

**Score: 9/10. I cannot sign off this revision yet: one accuracy regression in the new speed optimization needs fixing.**

The previous conditions are now satisfied. The export-preset repair passes, the supplied final PC results are recorded, and the Drive return test shows the expected gamma of **1.50**, with the edits and originals preserved. The earlier Stage 1 review item remains closed.

My Mac run passed **1,089 existing tests**. The release run also passed **117 existing engine checks**, including the reference images and your 21 scans. Two additional boundary tests exposed a problem that those existing cases do not cover.

## Blockers / Critical Risks

**No new critical file-loss or security problem was found.** The remaining merge condition is an image-correctness issue.

The reproduction uses generated pixel data. Your 21 scans passed the original-file preservation checks, and the reference image files remain unchanged.

## Moderate Improvements

**S2-FIN1 — the new power calculation can lift a pixel that should be black.**

A channel adjustment can land a tiny amount above the next black point. A strong master gamma then magnifies that tiny difference. In the reproduced case, a pixel that should be black gains a red value far beyond the project's allowed accuracy error.

I confirmed the problem through the actual rendering and sampling functions, including a release build. Both new tests pass on the earlier code, fail on this submission and pass when the shared power calculation returns to the established system function.

**The practical next step:** repair or remove this new approximation, keep the two regression tests, and check the final repair on Mac and PC. The engineer pack includes the exact case and a tested candidate fallback. There is no need to repeat the already-settled Drive or historical review work for a repair confined to the maths.

The reported PC speed improvement is useful. The Mac still runs the difficult case at about 29 updates a second against a target of 30; that accepted exception remains recorded. It does not justify sacrificing image accuracy or awarding 10/10 yet.

## What Looks Good

The previous file-safety repair and acceptance checks are complete. The rendering paths agree, the reference images are preserved, and the new calculation is isolated enough to repair without undoing the other Stage 2 work.

**Merge decision: hold this submission until S2-FIN1 is closed.** This is a focused correction to the latest optimization; the earlier findings remain closed.
