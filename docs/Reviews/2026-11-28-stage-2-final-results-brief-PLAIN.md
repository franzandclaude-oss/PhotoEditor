# Stage 2: the last results for the reviewer (plain English)

This is the plain version of `2026-11-28-stage-2-final-results-brief.md`, the note that goes with the final pack.

## What the reviewer asked for last time

The reviewer gave stage 2 **9 out of 10, accept with conditions**, and wanted three things before saying yes to joining it into the main version:

1. **Fix one small fault.** If a special system file (a "pipe") sat in the export presets folder with a `.json` name, the preset list could wait for ever. **Fixed on 27 November**, and the reviewer's own test now passes.
2. **A last full check on the laptop.** **Done**, on both machines, on the final version: every test passes (1072 on the laptop, 1089 on the Mac), the check pictures are unchanged, and the real scans open as they should.
3. **Finish the Google Drive test.** **Done both ways**: the laptop's half on 26 November, the Mac's on 28 November (you saw 1.50 in Levels, all other edits kept, no warnings). The reviewer also asked what happens with a folder copied before Drive has finished. We explain that it can't happen the way you work: you use the Drive website, which gives the folder as one finished zip or nothing.

## The one new thing for the reviewer to look at

After the last review you said "try it" to a speed-up, then "yes in stage 2": the editor now does its own "power" sums, eight at a time, instead of asking Windows or macOS for each one. The reviewer hasn't seen this code yet, so we ask them to check it, especially that the pictures stay within the accuracy the design allows (they do by our tests: the check pictures are the same as before).

- **Laptop:** dragging with five tools on `Lots.tif` went from 18.6 to about 26 to 27 changes a second.
- **Mac:** no change to dragging (about 29 on `Lots.tif`, still just under its 30 target; 35 on `BAD.tif`), because macOS's own sums were already that quick. The histogram is about a quarter quicker on both machines.

## What we ask for back

A score, a decision, any faults found, and a yes or no (with any conditions) on joining stage 2 into the main version.
