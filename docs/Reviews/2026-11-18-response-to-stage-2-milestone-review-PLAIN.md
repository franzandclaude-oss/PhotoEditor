# Our answer to the stage 2 milestone review, in plain English

The plain-English companion to `2026-11-18-response-to-stage-2-milestone-review.md`.

**The result:** the reviewer gave the Levels checkpoint 8/10 and said carry on, once three problems are fixed. Ste asked for all three to be fixed now. They are fixed. Billy first used the reviewer's own tests to show each problem happening, then fixed it. Those tests now pass.

1. **Escape coming too late.** If an eyedropper reading arrived at the same moment you pressed Escape, the reading still changed the photo. Now Escape is dealt with first, so a cancelled click changes nothing.
2. **The black eyedropper missing black.** With a very strong mid-tone setting, a tiny rounding error left the spot you clicked visibly grey. The eyedropper now keeps the full-precision reading, and it always rounds towards the side that makes the spot pure black. The white eyedropper does the same towards pure white. New tests check this over thousands of dark and light values, on colour and black-and-white scans.
3. **Export waiting forever.** If the chosen export name was a special system file (a "pipe") rather than a normal file, the app waited for it forever. Now the app never waits on it. It says the name "isn't an ordinary file" and asks for a different one.

Nothing you see in a normal photo changes, and nothing in your exported files changes.

**Next:** run the tests once on the PC. Then Curves (Task 13).
