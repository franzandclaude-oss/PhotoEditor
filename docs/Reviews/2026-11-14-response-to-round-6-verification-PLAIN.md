# Our answer to the final check, in plain English

> **Since changed:** the app no longer deletes the old file after Replace; it keeps it with `.replaced` added to its name. See `2026-11-14-response-to-round-6-cleanup-check-PLAIN.md`.

The plain-English companion to `2026-11-14-response-to-round-6-verification.md`.

## The short answer

The reviewer found one last gap in protecting your original. An export checked that its name was safe, and then, a moment later, wrote over whatever was there. If your original was moved onto that exact name in between, it was lost. Billy has closed that gap. Every check passes on the Mac: 517 tests, the golden pictures, and all 21 of your scans. ~~Next the PC runs the checks~~. **The PC has now run them (14 November): the Windows part of the fix built first time, all 515 tests pass, the reviewer's new test passes (the export stops and leaves the arrived file alone), and the golden pictures and all 21 scans pass. The optional USB stick check wasn't run, as there is no stick on the PC.** Next the reviewer takes a final look.

## What changed

- **The file goes in place in one step that can't overwrite anything.** The Mac and Windows each have a "move this here, but only if nothing is there" step built in. The app now uses it. If anything has appeared at that name, the export stops, leaves that file alone, and says: "Another file arrived at … while exporting, so nothing was replaced. Export again to choose what to do."
- **Replace still works, as you chose.**
  1. When you agree to replace a file, the app notes which file that is.
  2. At the very end, it moves that file aside under a visible name ending in `.replaced`, and checks it is the same one.
  3. Only then does it put the new export in place and delete the old file.
  4. If the check finds a different file, it puts that one back and stops.

  The "Replace …?" message is still true: the old file stays as it is until the new one is complete.
- **USB sticks:** on a Mac, a stick formatted for Windows (exFAT) can't do the safe move in one step. So there the app copies into a brand-new file, which also can't overwrite anything. Billy tested this on a pretend USB stick made on the Mac.

## Noted, not hidden

- The file you agree to replace is the one at that name when the export starts, a fraction of a second after you press Replace. Your scan is always protected regardless. Making it the exact file shown in the question would mean a bigger change, and the reviewer is asked whether it matters.
- One very rare case (something arriving at the same instant the old file is put back) is covered by how the code is built, not by its own test. If it ever happened, nothing is lost: the old file stays under its `.replaced` name, and the message says where.
- The Windows part of the fix can't be built on the Mac. The PC will build and test it first.

## What happens next

1. **On the PC:** Billy runs all the checks (515 tests expected) and the reviewer's new test.
2. **The reviewer** gets a final zip for a short check of this one fix.
3. **You** decide on stage 1.
