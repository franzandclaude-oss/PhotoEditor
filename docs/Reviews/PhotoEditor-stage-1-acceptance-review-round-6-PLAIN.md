# PhotoEditor — Stage 1 acceptance review, plain English

**14 November 2026 · reviewed snapshot c359791**

## Executive Summary

**Not ready for sign-off yet. Stage 1 readiness: 7/10.**

The application is substantially built. All **496 existing tests passed** on this Mac. I also checked the real photographs: **all 21 passed and remained unchanged**. The three reference renders matched exactly.

However, a new test found one problem that must be fixed before you accept Stage 1.

## Blockers / Critical Risks

**Export can overwrite an original after it has been renamed.**

If a scan is open, its original file is renamed, and another file takes the old name, export protects the replacement instead of the original. Exporting to the renamed original then replaces it and reports success.

I reproduced this using generated test files, not your photographs.

Billy needs to protect the identity of the file actually opened and refuse the operation safely when it has changed. The supplied test should pass on both Mac and Windows before sign-off.

## Moderate Improvements

- A valid colour-profile file of the wrong kind can stop the photo displaying. The app should recover using sRGB.
- The performance readout can show a 1.5-second stall as a zero gap. This does not prove the laptop is slow; it means that measurement needs correcting.

Prefer fixing both in the same milestone. They may be recorded as early-Stage-2 conditions, with the display issue fixed before broader screen testing and the readout corrected before the next performance assessment.

**Next useful step:** give Billy the engineer pack, fix the original-file protection first, run the tests on both computers, and return that commit for a focused acceptance check.

## What Looks Good

The earlier edits-file memory problems are now fixed and can be closed. Background saving and shutdown are better protected. The real-scan and colour checks provide strong evidence that the ordinary workflow works.

The previous 8/10 covered the headless foundation. This review includes the newly completed viewer and export paths, where the blocker was found.
