# Round 5 review: what we're asking for, in plain English

**What gets sent:** a zip of the code as it is now (the version that's saved on GitHub), plus the brief for the reviewer.

**What the reviewer is asked to check:**
1. **The colour code:** how the app converts colours accurately.
2. **Scan loading:** how the app opens your scans and keeps memory use under control. An earlier outside check of the code next to this one found six real problems, so it's worth a proper look.
3. **The save-and-reopen system:** autosave, undo, versions, and what happens when something goes wrong. Round 4 checked parts of this. This time we're asking for a look at the whole of it.
4. **Everything changed since round 4:** the four fixes, the autosave fix, and the new way of storing colour profiles in the edits file.

**What's left out:** the window and viewer (not built yet), and the on-screen colour check (you're doing that on the PC).

**What we want back:** a score, a list of problems (if any), tests that show each problem, and a yes or no on whether we can move on to building the viewer.

**Current state:** all 327 tests pass on the Mac, and the automatic checks on GitHub passed on both Mac and Windows.
