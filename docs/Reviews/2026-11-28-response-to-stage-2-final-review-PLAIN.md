# Our answer to the stage 2 final review (plain English)

This is the plain version of `2026-11-28-response-to-stage-2-final-review.md`.

**What the reviewer said:** 9 out of 10. Everything from before is closed (the preset fault, both machines' checks, the Google Drive test both ways). But the new "faster sums" could, in one rare setup (a pixel exactly on the Levels black point, with a very strong master gamma), turn a black pixel slightly red. That breaks the accuracy the design promises, so the reviewer held the merge.

**What we did (your choice, 28 November):** took the faster sums out. The editor's picture code is now exactly what it was before them, which the reviewer had already passed. We added the reviewer's two new tests: they failed with the faster sums in, and pass now.

**Checks on the Mac:** all 1084 tests pass (the 1082 from before plus the reviewer's two), the check pictures are unchanged, and the real scans open as they should. Speed is back to what it was: about 29 changes a second on `Lots.tif`, 35 on `BAD.tif`.

**What it costs:** the laptop goes back from 26 to 27 changes a second to 18.6 on `Lots.tif`. That is still above its target of 15. The faster sums can be tried again later, done safely.

**Next:** the laptop pulls this version and runs its checks (we expect 1067 tests to pass). Then the results go back to the reviewer for the final yes or no.
