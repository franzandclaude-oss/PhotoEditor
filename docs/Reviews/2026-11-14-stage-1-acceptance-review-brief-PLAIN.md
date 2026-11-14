# Round 6 review: what we're asking for, in plain English

**Why:** before you accept stage 1, an outside reviewer looks at the work with fresh eyes.

**What gets sent:** a zip of the code as it is once the PC has run its checks again, plus the brief for the reviewer.

**What the reviewer is asked to check:** everything built since the last outside check. That's most of what you can see and use, about 10,000 lines:
1. **Exporting:** the export window, the presets, the file writer, and today's speed-up. Above all, that an export can never damage your scan.
2. **The viewer:** zooming, panning, and drawing the photo in tiles.
3. **The window's buttons and messages,** especially closing the app and the "Discard" choices.
4. **The screen's colours and the notices.**
5. **The thumbnail strip.**
6. **Today's small fixes.**
7. **The final checks themselves:** do the golden pictures, the sample checks and the `--debug` numbers really measure what we say they do?

**What we tell them is already known,** so they don't spend time re-finding it:
- The memory gap in edits files from someone else (still open).
- The rare crafted-profile case (you accepted it as a known limit).
- The GitHub checks not running because of the spending limit.
- Two tests not yet written.
- The thumbnail cache that never shrinks, and the top bar wrapping onto several rows.
- The OneDrive check you chose to skip.
- That several PC checks were done by Billy rather than by you.

**One question we put to them directly:** the last reviewer said the memory gap in edits files from elsewhere should be fixed before stage 1 is accepted. We had planned it for before anyone opens edits files from other people. We ask them which it should be.

**What we want back:** a score, a list of problems (if any) with tests that show each one, and a clear answer: accept stage 1, accept with conditions, or not yet.

**Current state:** all tests pass on both computers (485 on the Mac, 483 on the PC, which can't run two Mac-only tests), and the golden pictures and all 21 sample scans pass on both.
