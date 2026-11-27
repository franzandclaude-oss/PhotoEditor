# What we're asking the outside reviewer this time (plain English)

**What it is:** a covering note for the outside reviewer. It goes with a zip of the project as it stands today. It's called *provisional* because two things are still to come: tonight's run on the laptop (step 30) and the Mac half of the Google Drive round trip. Their results get sent on afterwards. Neither should change any code.

## What we ask

1. **Close the last conditions on Windows.** Last time the reviewer passed our fixes on the Mac (9/10). They wanted three more things before they'd sign off the merge:
   - **The Windows results.** The laptop ran the fixes on 26 November and all 1016 tests passed.
   - **Your own run on the PC.** It passed.
   - **The "spare review" of two stage 1 jobs.** It turned out to be done already, back in round 5.
2. **Look over the loose ends.** These are everything we finished in stage 2 instead of carrying it into stage 3. Nobody outside has looked at them yet. In order of risk:
   - **How the editor writes files and never deletes them by name.** This covers:
     - the edits files;
     - the small preview pictures in the strip (now one per scan, overwritten in place);
     - the folder's remembered film;
     - the export presets.
   - **File work moved off the screen.** Two jobs that used to read files while you worked now run in the background, so the window never waits on a disk.
   - **Speed.** The PC made saturation and vibrance use quick lookup tables, which moves the picture by less than one step in 65,535. The Mac then made the sums run 64 pixels at a time, which changes no pixel. We ask the reviewer to confirm the first stays inside the accuracy rules.
   - **Smaller fixes.** These are:
     - the eyedropper after a turn;
     - a drag that comes back to where it started;
     - the export window's warning line;
     - a missing test.
   - **Your two ideas and the new panel names.**

## What we tell them is already known

- **One Windows limit in the preview store.** It can't refuse one rare kind of file (a "hard link").
- **A leftover after a crash.** Because nothing is deleted by name, a crash can leave a small temporary file behind.
- **The 35 mm scan on the Mac.** It drags at 29 a second, against a target of 30.
- **Files not saved for the reviewer.** The files from the old Levels-vs-Photoshop comparison were never saved into the project.
- **The old preview folder.** You can bin it by hand.
- **OneDrive replaced.** It's dropped, and the Google Drive round trip takes its place.

## What we want back

- **A score and a decision on merging stage 2 into the main version.**
- **The details of anything they find**, with a test for each confirmed problem.
- **Whether they want step 30 or the Drive round trip before they decide.**

**Test counts:** Mac 1081 passed, none failed. Laptop 1064 passed, none failed, on the code from before today's three changes. Step 30 expects 1065.
