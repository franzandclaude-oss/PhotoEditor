# Our answer to the stage 2 acceptance review, in plain English

The plain-English companion to `2026-11-26-response-to-stage-2-acceptance-review.md`.

**The result:** the outside reviewer gave stage 2 an 8/10 and said accept, once four problems are fixed. All four are now fixed. Billy first ran the reviewer's own tests against the latest code. Two of the problems had already been fixed after the Mac's review. The other two were still there, and are now fixed.

1. **A failed settings save could empty another file (the serious one).** When a save of your settings failed, the app tidied up by going back to its temporary file by name. If something had swapped that name for a link to another file, such as a scan, that file was emptied. Now the app holds on to its own temporary file from start to finish and never goes back to it by name. A swapped-in file is never touched.
2. **The settings list could get stuck.** This was already fixed after the Mac's review. As the reviewer also asked, the list now refuses links too.
3. **The Curves black eyedropper could miss pure black.** With a steep curve, a tiny rounding in the picked value showed up as a faint grey. Now the eyedropper uses the exact value and rounds towards black, as the Levels one already does. The white eyedropper does the same towards white. New tests check this over many dark and light values, on colour and black-and-white scans, with other tools on and off.
4. **A number typed for one curve point could land on another.** This was already fixed after the Mac's review, and the reviewer's own test passes.

Nothing you see in a normal photo changes, and nothing in your exported files changes. All 1029 tests pass on the Mac, and the check pictures and all 21 sample scans come out exactly as before. A separate check of the fixes found nothing wrong.

**Next:** the same checks on the PC (step 28, expected 1016 tests passing). **Done on the PC, 26 November: 1016 passed, none failed, and the settings saves work on Windows too.** Then the fixes go back to the reviewer to confirm. Your two before-merge items are settled. Your own run on the PC passed. The spare review of two stage 1 jobs turned out to be done already: the outside reviewer covered both in round 5 (13 November), and the two problems found there were fixed at the time.
