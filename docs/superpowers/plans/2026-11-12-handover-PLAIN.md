# Handover in plain English: picking up on the Windows PC

The plain-English companion to `2026-11-12-handover.md`. Brought up to date 13 November 2026.

## What to do on the PC

1. **Bring the PC up to date.** Billy downloads the latest work. You copy one small folder across from the Mac by hand: `spikes` (in the PhotoEditor folder). It holds the colour test program, which isn't stored online.
2. **Check that everything still works.** Billy runs all the automatic tests. 342 should pass on Windows (the Mac has two extra Mac-only tests).
3. **The colour check. Done on 13 November: the PC passed exactly, like the Mac.** Billy runs a small test program that shows coloured squares with known values. You take a screenshot (PrintScreen, paste into Paint, save it), and Billy checks that every square reached the screen with exactly the value put in. The Mac passed this exactly. Building the viewer depends on it.
4. **The next independent review. Done 13 November: 7 out of 10, approved on condition.** Nothing serious. Three moderate problems: colours can shift slightly when zoomed out with some colour profiles; a scan replaced by a black-and-white one can open but not display; and a tampered edits file can use too much memory before it is turned away. Billy fixes the first two before the viewer, and the third before other people test the app with their own files.
4b. **A second, in-house review of the same parts (13 November, on the PC).** Its findings are labelled IH-1, IH-2, … so they don't get mixed up with the independent review's. It found two serious problems the independent review didn't, both ways of losing unsaved edits after an unusual run of events (IH-1, IH-2), plus a group about pressing Discard while a save is still being written, which Billy will check before fixing. Details in `docs/Reviews/2026-11-13-in-house-review-round-5-PLAIN.md`. Billy fixes IH-1 and IH-2 before the viewer, together with the first two independent-review problems.

   **Progress, 13 November:** the first two independent-review problems, IH-1 and IH-2 are fixed, and so is the Discard group (IH-3 to IH-6). Discard now means "go back to what is saved or already on its way to being saved", the same rule the app uses when you leave a photo. So what you see after Discard is always what ends up on disk. Cancelling *Close without saving* no longer throws anything away. Every fix was first shown by a test that failed. The written response to both reviews is done (`docs/Reviews/2026-11-13-response-to-round-5-review-PLAIN.md`). Still to do before the viewer: the Windows run of the last fixes.
5. **The viewer is built (13 November).** This is the first part you can actually see: a window showing your scan, with zoom and pan. On the Mac, Billy checked it with screenshots. A colour scan, the raw HDRi scan and the long strip all open and fit the window, with no lines where the tiles meet. A file that isn't a scan shows a clear message, and the app stays open.
   **Your turn, on the Windows laptop:** open `35mm-colour/Few.tif` and check it is sharp at 100% (Ctrl+1). Zoom slowly in and out between about 30% and 95% over sky or film base, looking for faint lines where tiles meet. Pan around the long strip (hold Space and drag, or drag with the middle button). Try Open, dragging a scan onto the window, Ctrl+0 (fit), Ctrl+ plus and minus, and the scroll wheel.

## Where things stand

The hidden machinery is built and tested: reading your scans, colour handling, undo, versions, and safe saving and reopening. None of it has a window yet. The viewer comes next, then the panels, the thumbnail strip and export.
