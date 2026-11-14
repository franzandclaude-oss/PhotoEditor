# PhotoEditor — round 5, plain-English review

**13 November 2026 · reviewed snapshot e2d902d**

## Executive Summary

**7/10 for the foundation reviewed here.** The earlier serious saving problems are fixed, and the project is in a stronger position.

All 327 existing tests passed on this Mac. My additional checks found three moderate problems. I would give the foundation conditional approval, with the fixes below needed before full sign-off.

This score covers the parts built so far, without the window and viewer. It does not rate a finished, release-ready application.

## Blockers / Critical Risks

I found no new confirmed critical problem causing lost edits, a crash or a security breach in the reviewed parts.

The separate Windows screen-colour check still needs to pass before the viewer starts. This Mac review does not replace it.

## Moderate Improvements

1. **Colours can change when zooming out.** Some valid colour profiles describe red, green and blue differently. The smaller-image builder currently treats them alike. A test demonstrates a visible colour error.
2. **A replacement scan can open but fail to display.** When an old colour scan is replaced by a black-and-white one, opening finds a safe fallback profile, but drawing tries the old incompatible profile again.
3. **A suspicious edits file can consume excess memory before rejection.** The file-entry limit is checked after the ZIP reader has already allocated its directory. This needs an earlier resource check.

The engineer pack includes tests that reproduce all three problems.

**Next useful step:** have the engineers fix the two colour/display issues and pass the supplied tests. Once the Windows screen-colour check is also recorded as passing, start the viewer. Fix the edits-file resource limit before user testing with files from elsewhere.

## What Looks Good

Saving, recovery and background-job handling are much better protected. Large colour profiles are now shared in memory and stored once in each edits file. Older edits files still migrate correctly. The core colour-conversion precision checks also passed.

The next step is a small, targeted fix milestone, followed by the viewer.
