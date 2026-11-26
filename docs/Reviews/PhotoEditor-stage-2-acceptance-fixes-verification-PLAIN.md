# PhotoEditor — Stage 2 fixes, Mac progress report

**26 November 2026**

## Executive Summary

**Mac score: 9/10, up from 8/10. The four issues from the acceptance review are fixed and verified on Mac.**

Stage 2 is close to sign-off. The changes address the causes of the problems, and the original tests that exposed them now pass unchanged.

My full Mac run passed **1,029 tests, with no failures**. It included checks against your **21 scans**, including exports and checks that the originals stayed untouched. All five reference image files remain unchanged.

This is a positive verdict for the Mac work. The latest PC fixes and tests are scheduled for tonight; that is the next planned step in completing the cross-platform sign-off.

## Blockers / Critical Risks

**No new Mac blocker found.** The most serious issue — a failed settings save potentially emptying another file — is fixed. Cleanup and fallback copying now use the actual temporary file the app created.

The PC run still needs to confirm that Windows permits saving and renaming while that file remains open. There is no evidence of a failure there yet; the check has simply not run on the latest fixes.

## Moderate Improvements

The other three fixes are verified on Mac:

- Reading saved settings refuses a substituted pipe promptly instead of waiting indefinitely.
- The Curves black and white eyedroppers preserve the precision needed for steep curves.
- A number typed for one curve point no longer changes the next point selected. Pending text is intentionally cancelled when switching points.

**Next useful step:** run tonight's PC checks on the latest revision, especially settings saves and the image-output checks. Record the actual results, then complete the existing acceptance notes for the merge decision. The technical report identifies the exact checks for the engineers.

The previously accepted speed shortfalls remain on the improvement list. This recheck did not find a new performance problem or repeat the speed measurements.

## What Looks Good

The engineers have kept the tests that caught the bugs and added useful coverage around them. The fixes also preserve the earlier safety protections and reference outputs. The work is converging towards acceptance, with the Mac side now in good shape.
