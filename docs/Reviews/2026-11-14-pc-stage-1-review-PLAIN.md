# Stage 1 review from the PC, in plain English

The plain-English companion to `2026-11-14-pc-stage-1-review.md`. It is the PC's view of whether stage 1 is finished, written so it can be set beside the Mac's own review.

## The answer

**On the PC, stage 1 does everything it promised.** Nothing seen on the PC stands in the way of accepting it.

**Correction (after comparing with the Mac's review): the Mac is right on the one point where the two differed.** After the round 5 review, we wrote back that some small findings would be fixed or decided *before* stage 1 is signed off. This review put six of them down as "later", which broke that promise. Billy re-checked two of them on the PC, and they are still open. So they come first: the fixes are being done on the Mac now, and two of them are decisions for you. Everything else here stands, and the two reviews agree on every figure and every check.

**Done (14 November):** the Mac fixed five of the six, and you made the two decisions. Billy then ran every check on the PC once more: all 483 automatic tests pass, the PC still draws the test pictures exactly as the Mac does, and all 21 samples open and are left untouched. The promise is kept, and from the PC, stage 1 is ready for you to sign off.

**Also done (14 November):** the safety fix for edits files from other people (item 1 below) is in. Billy checked it on the PC: all 494 automatic tests pass. A deliberately oversized edits file is now turned away after using only a few kilobytes to a few megabytes of memory, where before it could use hundreds. The test pictures and all 21 samples still pass.

**And after the round 6 fixes (14 November):** all 505 tests pass on the PC, including the reviewer's new ones and the one that can only run on Windows. Billy also redid the dragging check with the fixed readout: 60 frames a second, the same while exporting, and no freeze anywhere near a second.

**And after the final check's fix (14 November):** the Windows part of the "never overwrite" fix built on the PC for the first time, and all 515 tests pass, including the reviewer's new one: an export now stops and leaves alone a file that turns up at its name at the last moment. The test pictures and all 21 samples still pass. (The optional USB stick check wasn't run: there's no stick on the PC.)

**And after the tidy-up fix (14 November):** export now deletes nothing but its own temporary file. On the PC all 516 tests pass, including the reviewer's, and the test pictures and all 21 samples still pass.

## The four promises

- **Every scan opens correctly.** All 21 of your samples open, show the right kind of scan and the right notice, draw on screen and export. Not one of them was changed by a single byte.
- **The long film strip and the HDRi RAW work.** The strip pans and zooms end to end without gaps. The HDRi opens as the raw negative it is, with its notice.
- **Speed and memory on the laptop are all inside their targets:**
  - an ordinary scan is sharp in a third of a second (target 2 seconds);
  - the big made-up 120 file is sharp in about a second (target 6);
  - a full-size 120 export takes about 5 seconds (target 30);
  - dragging runs at 60 frames a second, even during an export;
  - memory is about 1.2 GB at worst (target 2.5 GB).
- **A cyanoneg export went through cyanoneg** without Photoshop, with no colour error and at exactly the right size.

## Also checked on the PC

- **Colours:** the PC shows colours exactly as sent, and a scan matches Photoshop to within one step in 255.
- **Drawing:** the PC draws the test pictures exactly as the Mac does.
- **Every hand check:** the viewer, the editing controls, the thumbnail strip and export all pass.
- **The automatic tests:** all 479 pass.

## Left for later (none of them part of stage 1's promises)

1. ~~A safety fix before you open edits files made by someone else.~~ Now done.
2. ~~Some small edge cases found in the reviews.~~ Corrected: these come before sign-off (see the correction above). Now done.
3. The OneDrive test, which you chose to skip for now.
4. The thumbnail cache, which grows a little with every save.
5. The top bar, which spreads onto two or three rows with long file names.
6. You haven't yet judged by eye how smooth it feels on the PC; the smoothness figures come from the app's own readout.

## Where the two computers' reviews might differ

- The PC's review takes the Mac's half (its sample run and the check against Preview) from the written record; it didn't see them itself.
- Some timings were taken with the file already in the PC's memory, which makes them a little quicker than a first read from the disk.
- Many of the PC's hand checks were done by Billy driving the app, not by you at the screen.

## Recommendation

Accept stage 1 on the PC side once the six small findings are fixed or decided, as the Mac recommends. They now are, and the PC's checks pass, so stage 1 is ready for you to sign off. Merging into the main copy and planning stage 2 come after that, with your say-so.
