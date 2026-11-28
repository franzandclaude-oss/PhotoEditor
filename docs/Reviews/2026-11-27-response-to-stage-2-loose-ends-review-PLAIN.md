# Our answer to the loose-ends review (plain English)

**The review:** 9 out of 10, accept with conditions. Everything left over from the last review is closed, for Windows as well as the Mac, and your PC run and the stage 1 spare review are settled.

## The one new fault, and the fix

- **What it was:** a certain kind of special system file (a "pipe") sitting in the export presets folder with a `.json` name made the preset list wait for ever. After that, *Save as preset* would stick at "Saving…". The window itself kept working, and your photos were never at risk.
- **The fix (same day):** the editor now opens each preset without waiting, and skips anything that isn't an ordinary file. The settings presets already worked this way.
- **Proof:** the reviewer's own test failed on the old code and passes now. All the other export tests still pass, and on the Mac every check passes (1082 tests). Pictures and exports can't change; the fix doesn't touch them.

## What we agreed to

- **The laptop's check (step 30)** runs on the fixed version, and Billy notes exactly which version it was. **Done (27 November, version `1f5a407`):** all 1065 tests pass and the check pictures are unchanged. Dragging speed on the laptop is the same as before: 18.6 a second on `Lots.tif`, 28.4 on `BAD.tif`.
- **The Google Drive round trip** gets finished before the merge. The folder comes back to the Mac and should show the laptop's change; you'll do it next time you're at the PC.
- **A folder copied before Drive has finished:** this doesn't apply to you. You use the Drive website, which gives you the whole folder as one zip or nothing, so you can't open a half-copied folder. We've told the reviewer why. If you ever start using the Drive app, the check comes back.
- **The Mac speed** stays described as just short of 30 a second (29.4), not as meeting it.

## What's next

1. The laptop check tonight.
2. The Drive return trip, next time you're at the PC.
3. Those results go back to the reviewer.
4. Then the merge into the main version, when you say so.
