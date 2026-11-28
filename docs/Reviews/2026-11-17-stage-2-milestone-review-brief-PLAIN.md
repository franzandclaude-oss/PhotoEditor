# Stage 2 milestone review: what we're asking for, in plain English

**Why:** Levels now works from start to finish: the sums, the screen, dragging, undo, the histogram, the eyedroppers and the clipping marks. The curve editor comes next and is built on the same pieces. No outside reviewer has looked at any stage 2 code yet, so this is the moment for fresh eyes, before more is built on top. Building is paused until the report comes back.

**What gets sent:** a zip of the code as it is now (`PhotoEditor-stage-2-milestone.zip`), plus the brief for the reviewer.

**What the reviewer is asked to check,** most important first:
1. **The tone sums:** that Levels and the other tools work out the right answer, and that the screen, exports, previews and the histogram all use the same sums. Also that a photo with no tone set comes out exactly as it did in stage 1.
2. **Nothing lands on the wrong photo:** a late answer from the background, a held slider or an eyedropper click can never change another photo or version, bring back something you undid, or act after you pressed Esc. A whole drag is one Undo.
3. **The picture keeping up while you drag,** and the faster screen drawing (which is only ever used on screen, never in exports).
4. **Your edits files:** the new format, that damaged or tampered files are turned away safely, and that old files open and are brought up to date.
5. **The four things the last reviewer asked for at the end of stage 1** (the export questions and the screen-profile message). We ask them to say whether these can now be closed.
6. **The histogram and the Levels graph** (the Photoshop-style graph you chose).
7. **The Levels panel, the eyedroppers and the clipping marks,** including that the marks never get into an export.
8. **The checks themselves:** do the tests, the speed figures and the Photoshop comparison really show what we say they show?

**What we tell them is already known,** so they don't spend time re-finding it:
- With every tool on, `Lots.tif` updates 13 to 14 times a second on the laptop, short of the target of 15. You chose to carry on.
- The small things seen by hand: the "would overwrite" line that lingers, a new scan not showing in the strip, panning off the screen, and the top bar wrapping.
- A few small tidy-ups our own reviews left for later.
- That you did the milestone checks by hand on the PC yourself (all passed), after Billy's own; and then you did them on the Mac as well (18 November; all passed).

**What we want back:** a score, a list of problems (if any) with tests that show each one, and a clear answer: go on to the curve editor, go on with conditions, or not yet.

**Current state:** every test passes on both computers (812 on the PC; 816 on the Mac, which has 4 tests more for the Levels graph change), the check pictures and all 21 sample scans match exactly, and Levels matches Photoshop's to within about a hundredth of a brightness step.
