# Our answer to the stage 2 re-check, in plain English

The plain-English companion to `2026-11-14-response-to-stage-2-plan-recheck.md`.

**The result:** the reviewer accepted the plan, 8/10, on condition that three small fixes go in. They are now in the plan. Billy checked each one before accepting it.

1. **Shadows right at a black point.** One rounding step could still push a pixel onto the black point and turn a dark grey into pure black. That step now keeps full precision, and the test checks the final picture value, not just the input.
2. **A tile that can't be drawn** no longer stops the picture updating while you drag. The app shows its warning, and the next slider move goes ahead and tries that tile again.
3. **Eyedropper clicks** still count if the answer arrives after you let go of the mouse. Letting go cancels only an on-photo curve drag that hadn't started yet.

**Next:** building starts, as you said. Billy stops at the Levels checkpoint for you to try it on both computers. The reviewer looks again then.
