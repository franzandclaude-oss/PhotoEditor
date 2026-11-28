# Stage 2 plan, in plain English

The plain-English companion to `2026-11-14-stage-2-tone-and-colour.md`.

## What stage 2 gives you

By the end of stage 2 you should be able to take an 8-bit scan from opening it to an exported final photo, with tone and colour you're happy with, without Photoshop. On both the Mac and the PC, you'll have:

- a **histogram** of the finished picture, with an optional warning that shows where highlights or shadows are clipped;
- **Levels**, your most-used tool: built first, open at the top, with black, grey and white eyedroppers;
- **Curves**, with everything on the list you confirmed: as many points as you need, dragging, arrow keys, typed numbers, the histogram behind it, dragging on the photo itself, a marker showing where the pixel under the pointer sits, and eyedroppers;
- **colour balance** (temperature and tint), **saturation and vibrance**;
- **black-and-white conversion** with filter presets, and **toning** (sepia, selenium, cyanotype blue, or your own split between shadows and highlights);
- **saved settings** you can apply to another photo, including "copy from the previous photo" for a whole roll;
- **before and after**: hold a key, or split the screen, plus an on/off switch on every tool.

## How it's built (the short version)

- Every tool works on a copy of the picture's numbers on the way to the screen or the file. **Your scan is never touched**, as before.
- The screen, the exported file and the small picture in the strip all go through the **same code**, so what you see is what you get.
- If you haven't used any of the new tools on a photo, it comes out **exactly as it did in stage 1**, byte for byte. Billy checks that with the stage 1 reference pictures.
- Levels and Curves are **worked out exactly for every pixel**, with no shortcut table. The first plan used a table, and the independent review showed it would get the deepest shadows wrong at strong Levels settings.
- While you drag a slider, **the picture always keeps moving**. If a redraw is slow, a slightly softer version is shown during the drag, and it sharpens when you pause or let go.
- **Stage 2 deletes nothing.** The automatic clean-up of old thumbnails is left for later, as you chose.
- Your existing edits files will open, and from then on are saved in a new format. An older copy of the app will refuse a new-format file rather than quietly lose your tone settings.

## The order of work

1. **First, the four small items the reviewer asked for** at the end of stage 1 (the Replace and USB-stick messages, and the screen-profile message). They're closed first.
2. **Then everything for Levels, from start to finish:** the maths, the histogram, the panel, the eyedroppers and the clipping warning.
   - Before any panel is built, Billy **measures how fast the picture redraws** while a slider moves. The target is at least 15 times a second on the laptop and 30 on the Mac. If it's too slow, he fixes the speed first, so the panels are built on the final timing.
   - **Checkpoint:** you try Levels on both computers, and compare the same Levels settings in Photoshop and in the app. Anything that feels wrong is fixed before Curves starts.
3. Then Curves; colour balance, saturation and vibrance; black-and-white and toning; before and after; saved settings; shortcuts.
4. Finally the checks on both computers, the speed readings on the laptop, a Photoshop comparison for Curves, and your own test: two of your scans, one colour and one black-and-white, taken all the way to finished exports.

## Choices made for you (you can change any of them)

1. **Before/after:** "before" means all the tone tools switched off; your film setup and turns are kept. Hold the `\` key to see it, or use a split-screen view with a divider you can drag.
2. **Toning** is only offered on black-and-white photos (a greyscale scan, or after you turn on black-and-white).
3. **A toned greyscale photo** is exported in colour (Adobe RGB). A colour photo turned black-and-white can be exported as a true greyscale file if you choose.
4. **Black-and-white filter presets:** Neutral, Red, Orange, Yellow and Green, set up so that a grey stays the same grey, and so the filters behave like real ones (a red filter darkens a blue sky by about a stop and a half).
5. **Vibrance** goes easier on skin tones, as the design says.
6. **Levels and Curves** apply each colour's own setting first, then the overall one, as Photoshop does. You'll check this against Photoshop by eye at the checkpoint.
7. **Temperature and tint:** at the ends of the temperature slider, red and blue each move half a stop, in opposite directions; tint moves green half a stop. Brightness is kept. Easy to retune once you've tried it.
8. **Toning presets:** Sepia, Selenium and Cyanotype blue, with starting strengths Billy will tune with you.
9. **Clipping warning:** clipped highlights in red, clipped shadows in blue, as Lightroom does. Alt-dragging a Levels slider shows it too, as in Photoshop.
10. **The histogram** uses the same scale as Levels, so the sliders line up with it.
11. **Curve presets** are saved settings that hold just a curve, in the same Presets folder (in your Documents).
12. **"Unlimited" curve points** means up to 16 per curve: a little above Photoshop's 14, so nothing you'd do there is refused, and the limit stops a damaged file from holding millions. This changes something you confirmed in the design; **you agreed it on 14 November.**
13. **Saved settings:** a name that's already used is refused, never replaced, and the app never deletes saved settings.
14. **Curve points:** `+` and `−` jump between them, as in Photoshop.
15. **A toned photo** can't be saved as a greyscale file, because the toning would be lost. The app says so.

## Leftovers from stage 1

- **In this stage:** the four reviewer items, and the top bar spilling onto several rows.
- **Moved back to later, by your choice on 14 November:** the small-pictures cache that never shrinks. It grows by about 20 KB per save, so this is no hurry.
- **Still open:** two tests not yet written, the OneDrive check (which needs your say-so), and an outside read of two early parts of stage 1. That read will be offered to the stage 2 reviewer.
- The stage 1 handover stays until you say it can go. Stage 2 gets its own.

## What happens next

The in-house review is done (`docs/Reviews/2026-11-14-in-house-review-stage-2-plan-PLAIN.md`): 44 findings, all folded into the plan.

The independent review is done too (`docs/Reviews/PhotoEditor-stage-2-plan-review-PLAIN.md`): 7/10, with seven points, all now in the plan. What was done with each is in `docs/Reviews/2026-11-14-response-to-stage-2-plan-review-PLAIN.md`. The reviewer then re-checked the changes (`docs/Reviews/PhotoEditor-stage-2-plan-recheck-PLAIN.md`): 8/10, **accepted with conditions**. Three small fixes are now in the plan: shadow accuracy right at a black point, a tile that can't be drawn no longer holding up a drag, and an eyedropper click still counting if its answer comes after you let go.

**You said to start building on 14 November.** Billy builds task by task, each checked before the next, and stops at the Levels checkpoint (end of Task 12) for you to try on both computers. The reviewer's next look is at that checkpoint.
