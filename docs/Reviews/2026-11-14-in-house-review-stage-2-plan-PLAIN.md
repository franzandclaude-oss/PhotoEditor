# The in-house review of the stage 2 plan, in plain English

The plain-English companion to `2026-11-14-in-house-review-stage-2-plan.md`.

## The short answer

Three reviewers each read the plan with fresh eyes, one for the colour maths, one for the app and one for safety and testing. They found 44 things, and every one was real. Twelve would have caused real trouble if they'd been built as written. All of them are now fixed in the plan.

## The ones that mattered most

- **Your existing edits files would have looked damaged.** The plan moves edits files to a new format, but the old format wasn't wired up to be read, so every photo you've already edited would have opened as "damaged".
- **The stage 1 reference pictures would have been overwritten.** Making the new ones would have quietly replaced the old ones, which are the proof that nothing changed.
- **The picture wouldn't have moved while you dragged a slider.** It would only have updated when you let go. The plan now paces the redraws, and measures it the way you'll actually use it.
- **Before/after split screen** couldn't have worked: the two halves would have cancelled each other out.
- **Arrow keys in the curve editor** would have jumped to the next photo instead of nudging a point.
- **A slider still held, or a late eyedropper click,** could have changed the wrong photo, or undone your Undo. Every edit now carries a label saying which photo and version it belongs to, and anything stale is ignored.
- **A curve saved from the app could have reopened as "damaged",** because of a tiny rounding difference in how numbers were checked.
- **Black-and-white photos** couldn't have been exported as greyscale, and a speckle problem fixed in stage 1 would have come back.
- **The maths of Levels** was too rough in the deep shadows, and the tests would have missed it.

## Smaller changes you might notice

- **Black-and-white filters** now behave more like real coloured filters: a red filter darkens a blue sky by about a stop and a half, rather than barely at all.
- **Colour Balance** gets Photoshop's own shortcut (Cmd+B), and Alt-dragging a Levels slider shows clipping, as Photoshop does.
- **Saved settings** are stored more safely: a name already in use is refused rather than overwritten, and the app never deletes them.

## What I need from you

1. **Curve points.** The design says "unlimited" curve points. You agreed a limit, and asked for no more than needed: it is 16 per curve, a little above Photoshop's 14, so a damaged file can't hold millions. *(Settled 14 November.)*
2. **Three new small choices** (all in the plan's list, all changeable):
   - a saved-settings name that's already used is refused rather than replaced;
   - `+` and `−` jump between curve points, as in Photoshop;
   - a toned photo can't be saved as a greyscale file, because the toning would be lost.

## Next

The revised plan is ready for the independent review, if you'd like one, as we did for stage 1. Nothing gets built until you say so.
