# Our answer to the cleanup check, in plain English

> **Outcome:** the reviewer closed this last problem and recommended accepting stage 1. You accepted it on 14 November.

The plain-English companion to `2026-11-14-response-to-round-6-cleanup-check.md`.

## The short answer

The reviewer found that the tidy-up after an export could, at exactly the wrong instant, delete your original. Every deletion worked by checking a file's name and then deleting it. If your original was moved onto that name in between, it would go. Billy has removed those deletions. The export now deletes nothing except its own hidden temporary file. Every check passes on the Mac: 518 tests, the golden pictures and all 21 of your scans.

## What you'll notice

- **After Replace, the old export is still there,** beside the new one, with `.replaced` added to its name (`.replaced.2` the next time, and so on). It's yours to delete when you like, and it doubles as an undo if you replaced the wrong file. The Replace question now says this.
- **On a Mac, with a USB stick formatted for Windows (exFAT),** you can export under a new name as usual, but you can't replace an existing file there. The app tells you before anything changes and asks you to use a new name or move the old file away first. On Windows this doesn't arise.

## Noted, not hidden

- The `.replaced` files collect over time, one each time you replace the same file.
- If an export to such a USB stick fails part-way (if the stick fills up, say), an empty file is left with the new name, and you'd need to delete it by hand.
- The reviewer's two timing tests can't be used as they were: they test a check followed by a delete, and both are gone. Billy wrote tests that check the deletes stay gone.
- As the reviewer asked, there's a note for stage 2 about exactly which file Replace agrees to.

## What happens next

1. **On the PC:** Billy runs all the checks (516 tests expected). **Done (14 November): all 516 pass, with the reviewer's tests, the golden pictures and all 21 scans.**
2. **The reviewer** gets a zip for a short check of this change.
3. **You** decide on stage 1.
