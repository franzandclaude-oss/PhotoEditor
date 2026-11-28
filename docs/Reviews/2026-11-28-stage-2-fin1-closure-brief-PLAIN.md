# Stage 2: the fix for the reviewer's last finding (plain English)

This is the plain version of `2026-11-28-stage-2-fin1-closure-brief.md`, the note that goes with this pack.

**What the reviewer found last time:** the faster sums could, in one rare setup, turn a pixel that should be black slightly red. Everything else was closed.

**What we did (your choice):** took the faster sums out. The picture code is now exactly what the reviewer had already passed, plus the reviewer's two new tests, which failed before and pass now.

**Checks on both machines, on the same code:** every test passes (1067 on the laptop, 1084 on the Mac), the check pictures are unchanged and the real scans open as they should. Speed is back where it was: the laptop 18.8 a second on `Lots.tif` (target 15), the Mac about 29.

**One thing we tell the reviewer openly:** on the laptop, one old test failed once and then passed 20 times out of 20. Nothing it tests had changed, so we think it was a timing hiccup in the test itself, not a fault in the editor. The reviewer can say if they want it looked at.

**What we ask for:** a score and a yes or no on joining stage 2 into the main version.
