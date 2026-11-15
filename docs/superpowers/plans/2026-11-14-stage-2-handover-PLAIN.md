# Stage 2 handover in plain English

The plain-English companion to `2026-11-14-stage-2-handover.md`. Started 15 November 2026.

## What has been done: the first job of stage 2

When you accepted stage 1, the independent reviewer asked for three things about exporting to be put right first. Billy has done all three, on the Mac.

1. **Replacing a file you didn't see.** Before, when you chose *Replace*, the app checked the file only when the export actually began. If exports were queued, the file could have changed in the meantime, and the app would replace whatever was there by then. Now the app remembers exactly which file you agreed to replace (or that the name was free). If something is different when the export's turn comes, nothing is written, and the top bar asks: "{name} changed since you chose to replace it. Replace it now?" (or, if the name was free when you chose it and a file has turned up since, "A file called {name} appeared before the export started. Replace it?"). *Replace* looks again and goes ahead; *Cancel* drops that export. Your edits are exported as they were when you pressed *Export*, even if you've changed the photo since. If you open another photo before answering, the question goes and the top bar says that file wasn't exported, so the app isn't left holding the old photo in memory.
2. **A copy that fails part-way.** This only happens on the Mac; Windows always moves the file into place and never needs to copy. On a Mac, a USB stick formatted for Windows can't move files safely, so the app copies the export into place instead. If that copy fails (the stick is full, say), a file is left behind with the export's name. Before, the message just said "Couldn't save". Now it says exactly what happened: "Couldn't finish saving {name}: an empty file was left with that name. Delete it, or export under a new name." The app still never deletes a file by name, so it can never delete the wrong one.
3. **The kept `.replaced` copies.** Every *Replace* keeps the old file beside the new one, with `.replaced` added to its name. After 1,000 of them for the same name, there's no room for more. Now the app says so before it starts, in plain words: "There are already 1,000 kept copies of {name} (files ending .replaced). Delete some, or export under a new name." It never writes over a kept copy.

Also, the export window no longer touches the disk while you use it: making the folder and looking at what's already there now happen in the background, so the window can't stall on a slow or sleeping drive.

**The independent reviewer's own check for item 2** was done on a small pretend USB stick (a 16 MB disk image, formatted like a Windows stick and almost full). The copy ran out of room, the file it left was empty, the original was untouched, and the message was the one above. The pretend stick was then thrown away.

The work has had its first two reviews: it matches the plan, and the fixes asked for in the code review are made. All 540 automatic tests pass on the Mac.

## What to do on the PC

1. **Bring the PC up to date**, once you've said this work may be sent up.
2. **Billy runs all the automatic tests.** He expects 536 to pass on Windows. That number is worked out from the Mac's, not yet seen on the PC (a few tests are for one kind of computer only).
3. **Billy runs the export and picture checks** (the "golden" pictures and the 21 samples). Nothing about how pictures look has changed, so they should match exactly.
4. **Try it by hand, if you like.** Open any scan and press *Export…*:
   - Export to a new name: it goes straight away, as before.
   - Export to the same name again: it asks "Replace …?", and the old one is kept as `.replaced`, as before.
   - Type the scan's own name in its own folder: the window says it would overwrite your original, and nothing happens.
   - The new question: start a big export to a new name, and while it runs, export again to the same name. When the second one's turn comes, the top bar asks whether to replace the file the first one just made.

## Still to come in stage 2

- The fourth item from the independent reviewer (a message when the screen's colour profile can't be used, and not retrying a part of the picture that fails every time) is the next job.
- Two small things still read files while you use the window, and stay that way for this stage: the list of export presets (and saving one), and the list of scans in the thumbnail strip. Everything new in stage 2 reads files in the background.
- Nothing in stage 2 deletes files. Tidying up the small pictures the strip keeps waits for a later stage.
