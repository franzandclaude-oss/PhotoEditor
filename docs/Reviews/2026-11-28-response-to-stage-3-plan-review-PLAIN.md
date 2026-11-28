# Response to the stage 3 plan review, in plain English

The plain-English companion to `2026-11-28-response-to-stage-3-plan-review.md`.

## The short answer

The outside reviewer gave the plan 8/10 and asked for seven fixes before building. All seven are now in the plan, along with everything our own reviewers found and all your decisions. Most of the seven had also been found in-house, so each problem gets one fix.

## The seven fixes, simply

1. **Precision.** The conversion keeps its numbers in high precision right to the end, and rounds only once. A strong Levels setting can no longer magnify a tiny rounding difference into a visible colour change.
2. **Black and white points that can't be reached.** Some settings could never actually reach white. The app now keeps the settings within what's possible. If an eyedropper click asks for something impossible, it's refused with a message instead of quietly doing something else.
3. **Averaging samples.** An eyedropper now averages the right thing. The film-base, black and white eyedroppers average the negative. The Levels, Curves and Balance eyedroppers average the converted photo. Mixing them up gave very different answers.
4. **Auto's late answer.** While Auto works (under a second), edits wait, so its answer can never overwrite something you've just done.
5. **A speed shortcut from stage 2** now forgets what it saved whenever anything before Levels changes, so it can never show stale pixels.
6. **Reaching the border after trimming.** The film-base eyedropper shows the whole scan while you use it.
7. **Freezing and dust specks.** The app could have frozen during a drag; that's designed out. Dust specks could have become huge white blocks in resized JPEGs; the highlights now roll off gently, so they can't.

## Your decisions, as recorded

- All 15 choices take the reviews' recommendations: contrast leaves the middle where it is, highlights roll off softly, special film starts from a roll setting you've stored on purpose, pressing Auto again keeps your adjustments, the app remembers where the film base came from, and saved settings come in two kinds (film stock and film base).
- **Auto does colour only; you trim by hand.**
- **Long strips** (three 6×6 frames, or six 35 mm frames) are part of the speed and memory checks.
- Your raw sample's old curve is kept; opening a raw negative saves Auto's result; tone-only saved settings stay readable on the PC.

## What's next

You read the plain plan. Then the outside reviewer does a short, focused check of the changes, and building can start.
