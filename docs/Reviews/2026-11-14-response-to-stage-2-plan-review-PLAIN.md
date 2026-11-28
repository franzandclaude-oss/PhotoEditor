# Our answer to the stage 2 plan review, in plain English

The plain-English companion to `2026-11-14-response-to-stage-2-plan-review.md`.

## The short answer

The independent reviewer gave the plan 7/10 and asked for changes before building. They found seven things. Billy checked each one himself, and all seven were right. All seven are now fixed in the plan. No code has changed: this was the plan only.

## What changed

1. **The maths for Levels and Curves.** The plan used a shortcut table, and it would have got the deepest shadows wrong at strong Levels settings: in the reviewer's example, by nearly half the brightness range. Making the table big enough would have needed more memory than any computer has. Now every pixel is worked out exactly, with no table. It needs only a tiny, fixed amount of memory. The speed is measured before any panel is built.
2. **The thumbnail clean-up is out of stage 2**, as you chose. It could, in a rare setup, have deleted files outside its own folder. Stage 2 now deletes nothing. The clean-up waits for a later stage. The cache grows by about 20 KB per save, so there's no hurry.
3. **Saturation near black.** One sum could divide by zero, or jump wildly for a tiny slider move on unusual colours. It's replaced with one that never divides, so it's always smooth. Toning had a similar sum that turned out to be unnecessary, so it's gone.
4. **The picture during a slow drag.** If one redraw took longer than a set time, the plan would throw it away and start again, so on a slow machine the picture might never move. Now a redraw that has started always finishes. If redraws are slow, a slightly softer picture is shown while you drag, and it sharpens when you pause or let go.
5. **Late eyedropper clicks.** A click's answer could still arrive after you pressed Esc, changed channel or let go. Each click is now labelled with the exact use of the tool it belongs to, and anything late is ignored.
6. **Before/after.** The "before" picture would have been rebuilt at every slider step. It is now kept until something it shows actually changes.
7. **The optional fast screen shortcut** (only built if the laptop is too slow). One test demanded the screen and the export match exactly, which the shortcut can't promise. The exact test now runs without the shortcut. The shortcut gets its own check: at most one shade step off on screen, never in files.

## What the reviewer liked

How your existing edits files are protected, the safety of saving, the limits on damaged files, and doing Levels first with speed measured early.

## Next

The reviewer checks these changes. Nothing gets built until you say so.
