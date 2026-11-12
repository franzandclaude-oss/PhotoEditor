# The second review and what we did about it (plain English)

**Date:** 12 November 2026
The technical version is `2026-11-12-response-to-round-2-review.md`. That is the one to send to the reviewer.

## The short version

- The score stayed at **3 out of 10**. The reviewer says this is because nothing is built yet, and that the last revision "substantially" improved the design.
- They found **eight** new gaps. All eight were real, and all eight are now addressed in the plan. Nothing is disputed this time.
- They also corrected three things I got wrong in my last response. I've accepted all three.
- They recommended building one small piece first and testing it properly: **open a photo, edit it, save, close, reopen**. That is now in the plan as the first milestone.
- Nothing you decided has changed. The app still does the same things.

## Why new gaps keep appearing

Most of this round's gaps were in parts I added last time, and the pattern has repeated since. Before sending this back I had the revision checked in-house three times:

| Reading | Gaps found | Where |
|---|---|---|
| Outside review 1 | 11 | The original plan |
| Outside review 2 | 8 | Mostly parts added to answer review 1 |
| In-house pass 1 | 12 | Parts added to answer review 2 |
| In-house pass 2 | 9 | The fixes for pass 1 |
| In-house pass 3 | 5 | The fixes for pass 2 |

Everything found is fixed. But the last set of fixes has only been read by me, and on this record it probably still contains something.

The part of the app that saves your edits, closes, and reopens has many small steps that must happen in the right order. Reading a plan is a poor way to catch ordering mistakes; running tests is a good one. That is why the first milestone matters more than another round of reading, and the response says so to the reviewer.

## What changed, in plain terms

**The reviewer's eight findings**

| # | What could have gone wrong | What the plan now says |
|---|---|---|
| R2-B1 | The app could close while a save was still preparing its thumbnail, losing the last edit. | A save belongs to the saving system the instant it's requested. The thumbnail is made as part of the save and can never hold it up. |
| R2-B2 | After closing and reopening a photo, the first new edit could be thrown away as "old". | Saves are ordered by when they were asked for, nothing else. |
| R2-B3 | If a colour-profile change failed after you'd rotated, undo would remove the rotation and keep the failed profile. | The profile change is an ordinary edit. Refreshing the zoomed-out picture afterwards never touches your edits, so there is nothing to undo if it fails. |
| R2-B4 | Queued exports could each hold a full copy of a scan: up to about 3 GB. | One counter tracks every large picture held in memory, and nothing is loaded until it says there's room. Exports share one copy of the scan. |
| R2-B5 | While the app was checking whether edits still matched a scan, autosave could overwrite those very edits. | Until the check passes, or you decide, nothing is saved and nothing can be exported. |
| R2-M1 | Saving to the app's own folder (when a scan's folder can't be written) could leave the app thinking the save never finished. | It is now one save with one answer, wherever it lands. |
| R2-M2 | One of my colour claims was wrong, and a measurement didn't cover the full range. | Corrected, and the measurement now covers everything, on both computers. |
| R2-M3 | Export sizes such as zero, or absurdly large, weren't checked. | Every export size is checked before any work starts. |

**Found in-house, worth knowing about**

- A locked edits file could be mistaken for a missing one and then overwritten. It is now opened "look but don't save" until it can be read.
- An edits file made by a newer version of the app could be replaced by an older version. Now it never is.
- Edits made in the few seconds between pressing "next photo" and that photo appearing could be lost. The outgoing photo is now view-only for those seconds.
- A photo could get stuck, unable to be closed or left. There is now always a button that gets you out.

## Things that changed in the design, for you to know

None of your 18 decisions changed. Three details did:

1. **The first save of each scan takes a moment longer**, a second or two for a big scan, because the app records a full check of the scan file at that point. Closing straight after a first edit waits for it. This will be measured on the laptop.
2. **The backup edits file kept in the app's own folder** (used when a scan's folder can't be written) is now tied to where the scan is, not just what it contains. Otherwise a copy of a scan in another folder could pick up, and then remove, the original's edits. That file is also never deleted now, only renamed.
3. **"Start again" keeps your old edits** in a file ending `.replaced`, as before, but the way it's done is simpler and can't be skipped by accident.

## What to send back

The folder **PhotoEditor review round 3** on your Desktop holds:

1. `2026-11-12-response-to-round-2-review.md` — our answer to each finding (start here)
2. `2026-11-11-stage-1-foundation.md` — the revised plan
3. `2026-11-11-photo-editor-design.md` — the revised design
4. `PhotoEditor-production-readiness-review-round-2.md` — their report, for reference

## What to expect back

Probably **3 out of 10 again**, or 4. The reviewer has said twice that the score reflects there being no code. I'd read the result by two other things:

- **Does the list of serious problems come back shorter, and about smaller things?**
- **Do they agree it's time to build the first milestone?** That was their own recommendation.

If they find more gaps in the save-and-reopen part, that would not surprise me, and it would not change the next step: build that part first and let the tests find what reading can't.
