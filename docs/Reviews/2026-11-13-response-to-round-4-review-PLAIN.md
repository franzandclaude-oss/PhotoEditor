# Round 4 review: what was found and what Billy did (plain English)

**Date:** 13 November 2026

The reviewer found four problems and sent five small tests that each showed one of them going wrong. All five tests went wrong on our Mac too, so the problems were real. All four are now fixed.

**Where things stand:** all 316 tests pass on the Mac. That's the 302 from before plus 14 new ones. **They have not yet been run on the Windows PC.**

## The four problems

**1. Reopening a photo could show older edits than the ones you saved (the serious one).**
Each save carries a counter, and on reopening the app picks the save with the higher counter. After the app reloaded a photo whose file had changed, it started counting again from too low a number. So an older save could carry a higher counter than a newer one, and win.
*Fix:* the counter now never goes backwards while a photo is open, including after a reload, *Discard* or a late "saved" message.

**2. A damaged edits file could crash the app.**
A file claiming a ridiculously large counter made the next autosave crash.
*Fix:* the app now treats any counter too big to be real as a sign the file is damaged. It handles the file like any other damaged one: it uses the backup if there is one, or says so if there isn't. Counting can never overflow.

**3. Some colour profile choices made every later save fail.**
A very large colour profile, or lots of version copies of a medium one, made the edits file too big to save. The app only found out when saving.
*Fix:* the app now checks the size first. If it won't fit, it says so and changes nothing, so saving keeps working.
*Still to do:* a better long-term fix is to store each profile only once per photo instead of once per version. That changes the file format, so it's planned as its own step before anyone tests custom profiles.

**4. A slow colour profile could overwrite a newer choice.**
If you picked one profile file and then quickly another, the first could finish last and replace your second choice.
*Fix:* each choice now gets a number, and only the latest one counts. Undo, switching version or picking a built-in profile also cancels a choice that is still loading.

## What's next

1. Run all the tests on the Windows PC.
2. Then start the viewer: the part where you actually see the photo.

## Follow-up after the reviewer checked the fixes

The reviewer confirmed problems 1 and 2 are fixed on the Mac. They found two loose ends in problems 3 and 4. Both were real, and both are now fixed:

- **Deleting a version while a profile was still loading** could put that profile on the version that took its place. Now any change to the versions (add, delete or switch) cancels a profile that is still loading.
- **Undo could make the edits too big to save** in an unusual sequence. Now that Undo (or Redo) is refused with a message, and nothing changes.

Some tests also used to wait a fixed fraction of a second for something not to happen. They now wait for a definite signal, so they can't pass or fail by luck.

All 318 tests pass on the Mac. Still to do: run them on Windows, and reduce how much memory large colour profiles use, before anyone tests custom profiles.

## Second follow-up

The reviewer confirmed the last two fixes work. They found one more small case: picking a profile file, then Adobe RGB, then back to Auto, still let the old file win when it finished loading. Now any profile change you make cancels a file that's still loading, even if you change it back. A rotation still doesn't cancel it.

All 320 tests pass on the Mac. Still to do: run them on Windows, and the memory work for large colour profiles.

## Memory for large colour profiles

Before, every single edit made a full copy of a custom colour profile in memory. With a 1 MB profile, 200 edits kept around 280 MB of copies, which matters on the 8 GB Windows laptop. Now there is one copy, shared by every undo step and every version. A test proves it: 286 undo steps across 5 versions hold one copy.

Saved files haven't changed. They still store the profile once per version, and the app refuses anything that would make them too big to save. Storing it once per file would allow more versions with large profiles, but it means changing the file format, so it's left for later.

All 322 tests pass on the Mac.

## Windows test failures, and profiles stored once

**Windows.** The automatic checks on Windows had failed three times. The cause was a small real fault, not Windows itself. When a background task finished, the app restarted its half-second wait before autosaving, as if you had just made an edit. Now only a real edit restarts that wait. The checks pass on both Mac and Windows again.

**Saved files.** The saved file now keeps each custom colour profile once, however many versions use it. Before, each version kept its own copy, so a few versions with a large profile could make the file too big to save. Older files still open, and are saved in the new form the next time they're saved. A damaged file is refused, as before.

All 327 tests pass on the Mac.
