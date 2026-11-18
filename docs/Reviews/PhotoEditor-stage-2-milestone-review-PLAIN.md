# PhotoEditor — Stage 2 Levels milestone, plain English

**18 November 2026 — snapshot `86e7b4e`**

## Executive Summary

**Score: 8/10. My recommendation is to continue to Curves with conditions.**

The foundation is strong. I independently ran the supplied tests on this Mac: **816 passed, none failed, and five manual checks or measurements were skipped.** The real-scan test passed against all 21 local scans and confirmed their contents were unchanged.

I found three additional issues. Two should be fixed before Task 13; the third belongs before Stage 2 sign-off.

## Blockers / Critical Risks

**No new critical original-file loss or security breach was confirmed.** The four carried-forward Stage 1 fixes can be closed, with the separate export hardening item below still tracked.

## Moderate Improvements

1. **Escape can arrive too late within a frame.** If a sample finishes in the same frame you press Escape, the app applies the sample first. I reproduced this through the real window code. Fix before Curves.
2. **The black eyedropper can miss black at high gamma.** A tiny rounding error becomes a visible difference. The supplied test reproduces it using the real calculation and eyedropper. Fix before Curves.
3. **An unusual output target can leave Export waiting.** A named pipe is treated as a file to inspect and waits for a writer. Reject such targets safely before Stage 2 acceptance.

The engineer handoff includes reproducing tests and concrete fixes for all three.

The already reported slower redraws with several tools enabled remain on the final-stage acceptance list. Your decision to continue development is respected; the original speed targets stay recorded.

## What Looks Good

Old edits migrate safely, original scans remain protected, the tone calculation is shared across outputs, and the tests cover much of the difficult dragging and delayed-reply behaviour.

**Next useful step:** fix the two image-tool issues, run the supplied regressions and affected tests, then proceed to Task 13. Bring these closures and Curves' completed interaction tests to the next review.
