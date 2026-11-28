# The in-house review of the stage 3 plan, in plain English

The plain-English companion to `2026-11-28-in-house-review-stage-3-plan.md`.

## The short answer

Three reviewers each read the plan with fresh eyes: one for the conversion maths, one for the app, and one for safety and testing. They found about 60 things, and every one was real. Eleven would have caused real trouble if built as written. None of them changes what stage 3 is for; they are about getting the details right.

The plan isn't changed yet. It's with the outside reviewer too, so I'll wait for their findings and fix everything in one go.

## The ones that mattered most

- **The app could freeze** while you dragged a conversion slider, because of how the work was shared out between the computer's cores.
- **Dust specks would become white blocks with dark rings** in resized JPEG exports, even though the screen looked fine. The positive is now kept within sensible bounds above white.
- **The Levels and Curves graphs would have shown the orange negative**, not your converted photo.
- **You couldn't pick the film base by hand** once Auto had trimmed the border away, which is exactly what the "base estimated" notice asks you to do. The eyedropper will show the whole scan while it's in use.
- **Auto's answer could land on the wrong thing**, such as an untouched photo or one you'd switched away from and back to. It also had no safe way into Undo, so Undo, Discard or Start again could leave a photo stuck as a negative. Now, while Auto works (under a second), your edits wait for it.
- **"Copy from previous photo" wouldn't have copied the conversion**, which makes it useless for working through a roll.
- **Every preset you've already saved would have stopped loading.** Both old and new presets will load.
- **A rescanned photo of a different size** could carry a trim from the old scan that no longer fits it.
- **A damaged settings file** could feed bad numbers into a photo that then never saved.
- **The check that "nothing else changes"** would have been recorded after the change, so it could never fail. It will be recorded first, on both machines.
- **Adding the new edits-file format in the obvious way would have wiped the tone edits in all your existing edits files.** The plan's own test would have caught it, but the plan now says so outright.

## What I need from you

1. **Your raw sample's old edits.** You set a curve on it while it still showed as an orange negative. Should that curve be kept on top of the new positive, or cleared? *I'd clear it, because it was set for a different-looking picture.*
2. **Does just looking at a raw negative save an edits file?** Auto's result has to be stored somewhere, or Auto runs again every time you open the photo, possibly with slightly different numbers. *I'd say yes, save it. The file is hidden, like all edits files.*
3. **Presets you save that have no conversion in them:** should they stay in the old format, so the PC can still read them before it's updated? *I'd say yes.*
4. **Contrast.** As planned, the contrast slider mostly brightens or darkens the middle tones. *I'd change it so contrast spreads the tones apart and leaves the middle where it is.*
5. **Could you make one 120 HDRi RAW scan?** The speed target is for 120 film, and the only raw sample we have is 35 mm.
