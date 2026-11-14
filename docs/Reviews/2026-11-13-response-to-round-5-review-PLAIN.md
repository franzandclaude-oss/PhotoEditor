# Round 5 reviews: what was found and what Billy did (plain English)

**Date:** 13 November 2026

The plain-English companion to `2026-11-13-response-to-round-5-review.md`.

Two reviews looked at the same parts of the app. The **independent review** scored the foundation 7 out of 10, approved on condition, and found three moderate problems (R5-M1 to R5-M3). The **in-house review** found fifteen more, labelled IH-1 to IH-15. Two were serious, four moderate and nine small.

**Where things stand:** the five problems that had to be fixed before the viewer are fixed, plus the four Discard-related ones. Every fix was first shown by a test that failed, then made to pass. All 344 tests pass on the Mac. Both batches of fixes also pass on the Windows laptop (341 tests there; the Mac has a few Mac-only extras).

The reviewer also listed the Windows screen-colour check as still to do. It was actually done the same day, after the code was sent for review, and it passed exactly.

## The independent review's three problems

**R5-M1. Colours could shift slightly when zoomed out.** *Fixed.*
Some colour profiles treat red, green and blue a little differently. The part that makes the zoomed-out pictures treated all three the same way. Now each colour is handled by its own curve. Opening a colour scan takes about a hundredth of a second longer, which you won't notice.

**R5-M2. A scan replaced by a black-and-white one opened but couldn't be drawn.** *Fixed.*
The app now has one rule for this case, used for opening, drawing, saving and exporting alike. If the saved colour profile doesn't suit the scan, the app uses the scan's own profile for now and puts up a notice saying so. Your saved choice isn't changed behind your back, and nothing is written just because you opened the photo.

**R5-M3. A tampered edits file could use too much memory before it was turned away.** *Agreed, not yet fixed.*
This only matters for edits files that come from somewhere else. It will be fixed before anyone tests the app with files like that, together with a similar in-house finding (IH-14).

## The in-house review's problems

**IH-1. Cancelling "Try again" could delete changes being held for you.** *Fixed.* They stay held, with their notice.

**IH-2. Discard could make edits that never reached the disk look saved.** *Fixed.* Discard goes back to those edits but keeps them marked unsaved, so they still get saved and the app still asks before you leave.

**IH-3 to IH-5. Pressing Discard while a save was still being written** could leave the disk and the screen disagreeing, or bring back edits you'd discarded. *Fixed.*
Discard now means "go back to what is saved or already on its way to being saved". That's the same rule the app already uses when you leave a photo. So after Discard, what you see is always what ends up on disk, and pressing it twice changes nothing.
One thing to know: after you answer "Keep edits" or "Start again", Discard can undo that answer only in the first half-second, before saving starts.

**IH-6. Cancelling "Close without saving" still threw things away.** *Fixed.* Nothing is thrown away unless the window actually closes.

**IH-7 to IH-15. Small items:** mostly edge cases, wording, and gaps in the tests. Each has a proposed fix or decision in the full response. They'll all be dealt with before stage 1 is signed off. One of them (IH-9, about the save system if something goes badly wrong) comes before the close button works in the real window.

## What's next

1. Check that the automatic tests pass on Windows for the last small addition.
2. Then build the viewer: the first part where you actually see your scan.
3. Before anyone tests with edits files from elsewhere: R5-M3 and IH-14.
4. Before stage 1 is signed off: the small items.

## Where the small items stand (14 November, at the stage 1 review)

- **Fixed, each with a test:** the mix-up when you discard changes while an older copy is reloading (IH-7); a test that depended on a fixed wait (IH-8); the "same file?" check that was too trusting when the computer doesn't report a file's date (IH-11); the "not enough memory" message that now says "this file changed" (IH-12); and two test tolerances that were looser than they should be (IH-15). IH-9 was fixed earlier.
- **Decided:** a precision measurement that can't run in the automatic checks is run by hand at every stage review on both computers. It was run on the Mac today and matched the earlier figures exactly.
- **Decided by Ste:** IH-10, the app keeps setting old edits in its own folder aside (kept, never deleted), and its message now says so. IH-13, the rare crafted-profile case is written down as a known limit.

Every small item is now fixed or decided, as promised before stage 1 sign-off.

## The tampered-edits-file problem, fixed (14 November)

Before the outside stage 1 review, at your request, Billy fixed R5-M3 and IH-14. An edits file made up to be harmful could make the app use a great deal of memory before turning it away. In the reviewer's own test that was 43 MB at once, and in Billy's tests up to 101 MB.

The app now checks the file's table of contents with strict limits before anything else reads it. While it reads the edits themselves, it stops any list the moment it passes its limit. The reviewer's test now shows at most 64 KB used before the file is turned away.

Billy also saved a real edits file in the old format, made by the old version of the app, and checks that today's app still opens it correctly.
