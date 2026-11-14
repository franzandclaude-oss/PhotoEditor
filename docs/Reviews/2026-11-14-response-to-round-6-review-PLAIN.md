# Our answer to the round 6 review, in plain English

The plain-English companion to `2026-11-14-response-to-round-6-review.md`.

## The short answer

The reviewer found three problems. Billy has fixed all three, as you chose, and each fix has a test that failed before and passes now. Every check passes on the Mac: 507 tests, the golden pictures, and all 21 of your scans. ~~The PC still has to run the checks~~. **The PC has now run them (14 November): all 505 tests pass, including the Windows-only one, and the reviewer's three new tests, the golden pictures and all 21 scans. Dragging the big photo with the fixed readout: 60 frames a second, and the same while it exports, with no freeze anywhere near a second (the longest pause was 64 ms).** Next the reviewer takes a short final look before you decide on stage 1.

## The three fixes

1. **Export can no longer overwrite a renamed original (the blocker).**
   - The app now remembers the identity of the exact file it opened, not just its name, and refuses to write over that file wherever it has moved.
   - As you chose, a renamed scan can still be exported under any other name, because the photo is already in memory.
   - If the computer can't say which file is which, the app now refuses to replace an existing file, rather than guess. A new file is always fine.
2. **A screen profile of the wrong kind** (a black-and-white one, say) is now ignored, and the app uses standard sRGB, so the photo always draws.
3. **The `--debug` freeze readout** now catches stalls of a second or more. The old figures were right about short hiccups (it showed anything under a second), but they couldn't prove there was never a longer freeze. So the dragging check on the laptop gets done once more with the fixed readout.

## What happens next

1. **On the PC:** Billy runs all the checks (505 tests expected) and the reviewer's new tests. Then, with `--debug`, he drags the big photo around, both on its own and while an export runs, and notes the corrected "longest gap". If you'd like to be at the screen for that part, it's a chance to judge the smoothness by eye too.
2. **The reviewer** gets a final zip for a short, focused check of these fixes.
3. **You** decide on stage 1.

## Noted, not hidden

- If the app can't read an existing file, it won't replace it with an export, and the message says that would overwrite your original. We don't know of this happening on a normal disk; it's the safe choice.
- One very narrow moment on Windows, just before an export is put in place, is still covered only by an older protection. It's already on the list of known items.
- Two small things the reviewer mentioned are left for stage 2: the screen-profile fallback happens silently, and a tile that keeps failing for some other reason would keep being retried. We know of no such case now.
