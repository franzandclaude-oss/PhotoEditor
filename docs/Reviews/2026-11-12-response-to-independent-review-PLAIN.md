# The independent review and what we did about it (plain English)

**Date:** 12 November 2026
The technical version is `2026-11-12-response-to-independent-review.md`. It says the same things in more detail and is the one to send to the reviewer.

## The short version

- The reviewer found **eleven** gaps in the plan. All eleven were real.
- **Ten** are fixed the way the reviewer asked, or more strictly.
- **One** (the "has this scan changed?" check) is fixed a different way. The reasons are below, and we've asked the reviewer to judge them.
- Nothing you decided has changed. The app still does the same things. The changes are about how safely it does them.
- The reviewer's score of 3 out of 10 is for "ready to ship". Nothing is built yet, so it could not be high. They called the overall design credible.

## The six serious ones

| # | What could have gone wrong | What the plan now says |
|---|---|---|
| B1 | Two automatic saves could finish in the wrong order, so an older save replaced a newer one. Or the app could close before the last save landed. | Only one thing in the app ever writes your edits, and it writes them strictly in order. Every save is numbered. The window won't close until the last save is safely on disk. If a save fails, the app tells you and keeps trying. |
| B2 | After the app rescued your edits from the backup copy, the next save could copy the damaged file over that good backup. | A damaged file is never copied into the backup. At every moment there is at least one good copy of your edits, even if a save is interrupted at the worst point. |
| B3 | Two exports to the same file name shared one temporary file and could spoil each other. | Every export gets its own temporary file and only ever tidies up its own. Exports run one at a time. An existing file stays intact until its replacement is complete. |
| B4 | Changing the colour profile of a scan re-read the edits from disk, where they might not be saved yet. Your change, and any rotation just before it, would vanish. | The app no longer goes back to disk for this. It rebuilds the picture from what is already in memory, so nothing is lost. |
| B5 | A damaged file that claimed to be enormous could make the app grab all the memory and crash. | Every size a file claims is checked before the app acts on it. A file that doesn't add up is refused with a plain message. |
| B6 | Flicking quickly through big scans could leave several in memory at once, more than the laptop can hold. | At most two scans are held at once. Work for a photo you have already left is dropped before it starts, not done and then thrown away. |

## The five smaller ones

| # | What could have gone wrong | What the plan now says |
|---|---|---|
| M1 | The check for "is this still the same scan?" only looked at the start and end of the file. | Fixed differently from the reviewer's suggestion. See the next section. |
| M2 | Faint lines between the screen tiles when zoomed out. | Each tile now carries a one-pixel border from its neighbours, which removes the lines. A test proves it. |
| M3 | One colour test was too forgiving, and another didn't prove what it claimed. | The test is stricter, its allowance is now measured rather than estimated, and a new test proves the point properly. |
| M4 | The app re-read the monitor's colour profile from disk every second, on the part of the app that draws the screen. That can cause stutter. | The reading now happens in the background. |
| M5 | Editing an early repair didn't refresh a later clone that had copied from that spot. | The design now says every later repair that used those pixels is refreshed. This matters in stage 4. |

## The one where we disagreed (M1)

**The problem.** If a scan is replaced by a different one with the same name, the app must notice, so it doesn't put old edits on a new picture. It does this with a "fingerprint" of the file. The old fingerprint only sampled the start and end of the file.

**What the reviewer wanted.** Check the entire file, every time a photo is opened.

**Why we didn't do exactly that.** It would mean reading each scan twice on every open. On the laptop that eats a large part of the time we've promised for opening a big scan, every single time, to guard against something rare.

**What we did instead.**
1. The fingerprint now samples 34 places spread through the whole file, not just the two ends. That takes a few thousandths of a second.
2. The app also remembers the file's "last modified" date.
3. If the date has changed but the fingerprint hasn't, the app does the reviewer's full check, in the background, while you're already looking at the photo. If the file turns out to be different, you get the "This scan has changed" message.

**What this gives up.** One case slips through: a change that keeps the file exactly the same size, happens to miss all 34 sampled places, and also leaves the file's date untouched. That takes a program deliberately faking the date. A re-scan can't do it, because film grain makes every scan different everywhere.

**Even then,** your original scan is never altered and your edits can be removed. The worst outcome is edits shown on the wrong picture without a warning.

We've laid this out for the reviewer and asked them to say whether they accept it.

## Two things we've flagged for the reviewer

- **M1**, above.
- **A tiny gap on the Mac (B3).** The "never overwrite the original scan" protection is complete on Windows. On the Mac there is a gap lasting less than a thousandth of a second during an export, which another program would have to exploit on purpose. We think that's acceptable and have asked the reviewer to confirm.

## What to send back

The folder **PhotoEditor review round 2** on your Desktop holds:

1. `2026-11-12-response-to-independent-review.md` — our answer to each finding (start here)
2. `2026-11-11-stage-1-foundation.md` — the revised plan
3. `2026-11-11-photo-editor-design.md` — the revised design
4. `PhotoEditor-production-readiness-review.md` — their own report, for reference
