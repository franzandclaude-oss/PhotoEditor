# In-house review alongside round 5, in plain English

The plain-English companion to `2026-11-13-in-house-review-round-5.md`.

**This is not the independent review.** That one is the round 5 review (7 out of 10, approved on condition, problems R5-M1 to R5-M3). This is a second, in-house read of the same parts of the app, done on the Windows PC on 13 November. Its findings are labelled **IH-1, IH-2, …** so the two lists never get mixed up.

The two reviews found different things. Neither found the other's problems.

## The two serious ones (checked by Billy against the code)

- **IH-1.** A photo opens read-only because another program has its edits file locked, so your unsaved changes are kept to one side. If you press "Try again" and then cancel, or the reopen fails, those changes are deleted without asking.
- **IH-2.** A save fails and is held. You reopen that photo and press Discard. The photo then looks saved although nothing reached the disk, so leaving it loses those edits.

Both need an unusual run of events, but both lose your work, so they are fixed before the viewer, together with R5-M1 and R5-M2.

## A group to confirm, then fix

**IH-3, IH-4 and IH-5** are all about pressing **Discard while a save is still being written**. The edits you discarded can still end up on disk, or come back on a second Discard. Nothing is lost for good, but Discard doesn't always do what it says. **IH-6:** cancelling after "Close without saving" doesn't bring back what that threw away. A reviewer found these, but Billy hasn't checked them against the code yet; he'll do that before fixing them.

## Small items

IH-7 to IH-15 are edge cases and gaps in the tests. Examples: a test that could pass without really checking anything; a "not enough memory" message where "this file changed" would be right; a tampered edits file costing too much memory before it's refused (fixed together with R5-M3).

## What was fine

Colours come out exact. Memory is checked before it's used. Damaged files are refused without crashing. An older save never overwrites a newer one. Old-layout edits files still open correctly. The autosave fix works.

## Order of work

1. Before the viewer: R5-M1, R5-M2, IH-1, IH-2.
2. Same round, once confirmed: IH-3 to IH-6.
3. Before other people's edits files are opened: R5-M3 with IH-14.
4. Small items where cheap, or a written decision not to.
