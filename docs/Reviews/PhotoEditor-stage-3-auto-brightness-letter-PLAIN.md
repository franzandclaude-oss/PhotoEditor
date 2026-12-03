# Plain version: the letter about Auto being too dark

3 December 2026. This is the short version of `PhotoEditor-stage-3-auto-brightness-letter.md`.

**What we found.** When the editor turns a film negative into a positive with Auto, the picture comes out about one stop darker than SilverFast's. On two test pictures, adding about one and a bit stops of brightness makes the editor almost the same as SilverFast (the grey picture goes from clearly different to nearly identical). Ste prefers SilverFast's brighter look. A third picture was a bad sample, so we left it out. Three pictures is not many.

**What we have not done.** The editor has not been changed. We only tried it in the test tool.

**The question for the reviewer.** Should Auto be made brighter, and where?

**The ways to do it:**
- **A.** Make Auto start with the brightness slider already raised by about 1.1 stops. Smallest, easiest to undo. But the slider no longer starts at zero for a neutral picture.
- **B.** Brighten the underlying curve as a new version of it. Cleanest, but old saved edits need the old version kept, so more work and more testing.
- **C.** Change how Auto picks white, so each picture brightens by its own content. Might suit different pictures, but it could change colours too. Needs many more pictures.
- **D.** Give the user a switch between the two looks.
- **E.** Leave it. People raise brightness by hand.

**Our lean.** Do A first, check it on more pictures, move to B if it holds up. Not decided.

**What we ask the reviewer.** Is matching SilverFast a good goal? Which option? One fixed lift, or one that depends on the picture? How many more pictures before we trust it? Is there a fault in how we measured?
