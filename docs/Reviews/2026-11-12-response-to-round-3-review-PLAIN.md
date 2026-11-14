# The final review and what we did about it (plain English)

**Date:** 12 November 2026
The technical version is `2026-11-12-response-to-round-3-review.md`.

## The short version

- The reviewer says **go ahead and build** the first piece: open a photo, edit it, save, close, reopen.
- They found **three** more gaps. All three were real and all three are now fixed in the plan.
- The score is still **3 out of 10**, because nothing is built yet. It can only move once there is working code and test results.
- The next review will be of working code, not documents.
- None of your 18 decisions changed.

## The three fixes

| # | What could have gone wrong | What the plan now says |
|---|---|---|
| R3-B1 | Your edits file is damaged and the app recovers from its backup. You choose *Start again*, and that save fails partway. The backup had already been moved, so the app could no longer recover by itself. | The backup is copied to the side, never moved. The original stays put until the new save has fully succeeded. |
| R3-B2 | A save finishes while you are still editing. The app wasn't told exactly what had been written, so "discard unsaved changes" could take you to the wrong state. | Each finished save hands back the exact copy it wrote, and the app remembers that. |
| R3-M1 | Opening a photo while two thumbnails were being made could use about 660 MB of temporary memory, not the 220 MB planned. | Only one big temporary block may exist at a time. A thumbnail that has to wait simply tries again a moment later. |

R3-B1 was in the last set of fixes, the ones only I had read before sending.

## What happens next

1. The first piece gets built, with these three fixes and their tests included.
2. It counts as done only when its tests pass on both Mac and Windows, and the save and reopen timings are written down.
3. That working piece goes for review before the viewer (the part you see) is started.
