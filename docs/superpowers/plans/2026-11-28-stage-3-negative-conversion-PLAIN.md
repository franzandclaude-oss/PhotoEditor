# Stage 3: Turning raw negatives into photos (plain English)

This is the plain-English version of `2026-11-28-stage-3-negative-conversion.md`. **Revised on 28 November** after the in-house review, the outside review (8/10) and your decisions. **Then rechecked: 9/10, building can start.** The recheck's five small corrections, and the points from my own check of the revision, are now in too.

## What stage 3 is for

Today a SilverFast **HDRi RAW** scan of a negative opens as an orange negative. After stage 3 it opens as a proper positive photo, close to what SilverFast would have made. You can then adjust it by hand, and trim off the film border, until it matches or beats SilverFast. Long scans work too: a strip of three 6×6 frames (the 120 holder's length) or six 35 mm frames, for your double exposures and extended frames.

**Stage 3 is done when** one frame, scanned both ways (an 8-bit SilverFast positive and an HDRi RAW), comes out of the editor at least as good as SilverFast's version, in your judgement. At that point you can switch all new scanning to RAW.

## How it works, in one paragraph

The editor reads the clear film at the edge of the frame (the "film base", the orange mask) and divides it out. It then works out how dense each part of the negative is, colour by colour. It sets where black and where white fall in each colour separately, which is what makes greys come out grey. Then it turns the negative into a positive with a curve like a print's. You can brighten it (exposure) or make it punchier (contrast). Contrast spreads the tones apart and leaves the middle where it is. The brightest highlights roll off gently instead of shooting up. Everything after that (Levels, Curves, Colour Balance and the rest) is stage 2's tools, working as they do now. **Auto** does the colour part once, when the photo is first opened. It never trims; you trim by hand. After that, nothing changes by itself.

## What you'll see

- **A new Negative Conversion panel** under Film Setup, for raw negatives only (colour and black-and-white). It has:
  - the film base, with an eyedropper to pick it, and a note of where it came from (the border, the roll, an estimate, picked by you, or a preset);
  - an **Auto** button. Pressing it again redoes the base and the black and white points, but keeps your exposure, contrast and balance;
  - **Exposure** and **Contrast**;
  - **Shadows** and **Highlights** balance for red, green and blue;
  - **Black** and **White** eyedroppers;
  - **Trim…**, to set the border trim on the photo by dragging its edges;
  - **Use for this roll**, which stores this frame's conversion as the roll's setting for that folder.
- **Film Setup gets Redscale and Cross-processed** tick boxes beside Souped (as agreed on 27 November). If any of the three is ticked, Auto doesn't correct the colours when the photo opens, so the film's colours are kept, and a notice says why.
- **Two kinds of saved setting** for negatives:
  - a **film stock**: how a film converts (black and white points, balance, exposure, contrast), to use as a starting point;
  - a **film base**: one roll's measured orange mask.
  - Neither ever includes the trim. "Copy from previous photo" carries the conversion too.
- **While Auto works** (well under a second), the photo shows "Working out the conversion…" and edits wait for it. That way its answer can never undo something you've just done.
- Black-and-white negatives work the same way, on their one channel.

## What changed after the reviews

- **Things that would have gone wrong are fixed in the plan.** The app could have frozen during a slider drag. Dust specks could have turned into white blocks in resized JPEGs. Your existing presets and tone edits could have been lost. "Copy from previous" wouldn't have carried the conversion.
- **The numbers are kept more precise** until the very end of the conversion, so a strong Levels setting can't magnify a tiny rounding error into a visible colour difference.
- **Auto does colour only. You trim by hand**, as you do in SilverFast now. Auto still looks for the border, but only to read the film base and to keep the border out of its colour measurement.
- **Strips are tested**: a three-frame 120 strip and a six-frame 35 mm strip go into the speed and memory checks on both machines.
- **After the recheck**: Auto can no longer mistake bare light from an open holder or sprocket holes for film; a white point is only allowed if the scan can really reach it; and if you switch photos while Auto works, an old answer can't unlock the new one.
- **Your decisions** are all in (see below).

## The order of work

- **Step 1: the Mac speed job left over from stage 2** (the outside reviewer's suggestion). Measure first; only keep a change if the picture stays exactly the same.
- **Steps 2 to 9: the engine first, then speed, before any panel**, as in stage 2. The milestone at the end of this part, on both machines: you open a copy of the HDRi RAW sample and see a positive in under 6 seconds on the laptop. Then you try Souped on a copy, export, reopen, and say whether Auto alone is a fair start. The outside reviewer looks at the work here, too.
- **Steps 10 to 14: the panel, the eyedroppers, the hand trim, the saved settings**, then before/after, a shortcut and the notices.
- **Steps 15 and 16: your scans**: black-and-white RAW, then the benchmark frame (a small tool measures how close we are to SilverFast, and your eye decides), plus a few other scenes so the settings aren't tuned to one frame.
- **Step 17: checks on both machines, speed and memory on the laptop (frame and both strips), then the reviews and your decision.**

While stage 3 is being built, anything it saves opens read-only on the older version. So hand checks use copies, and the PC moves to the stage 3 branch when it starts testing.

## The scans this needs from you, and when

None to start. Everything up to step 15 runs on test negatives the program makes itself, plus the one HDRi RAW sample you already have.

- **The same frame as 8-bit SilverFast and as HDRi RAW:** step 16, but sooner is better, so it can guide the default look.
- **A 120 HDRi RAW strip of three 6×6 frames:** for the speed and memory checks (step 9 if you have it by then, otherwise step 17).
- **Two or three other frames** of different kinds of scene, such as a sunset, something low-contrast, or a double exposure: step 16.
- **A black-and-white 16-bit HDR RAW:** step 15.
- **A cross-processed scan** (any kind for now), and **a souped RAW** if you have one: step 16.

Copy them into `samples/` on both machines (it isn't stored on GitHub).

## Your choices (all decided on 28 November; you can still change any)

- **C1.** Temperature and tint stay in Colour Balance, right below. There isn't a second pair in the conversion panel.
- **C2.** The converted photo's colours are treated like your raw slides' (Adobe RGB).
- **C3.** The "print" curve has a soft toe into black and a soft roll-off above white. Contrast leaves the middle tones where they are. The look is fine-tuned on your benchmark frame and checked on other scenes.
- **C4.** Auto puts black and white just inside the darkest and brightest 0.1 % of each colour. It measures inside your trim if you've set one, and otherwise leaves out the border it found.
- **C5.** You trim by hand. The trim is for raw scans only; ordinary (developed) scans get proper cropping in stage 7.
- **C6.** Souped, redscaled or cross-processed: the orange mask is still removed, but nothing else is automatic. The photo starts from the roll setting you stored with *Use for this roll*, if it's for that film, or else from plain defaults. It never starts from whichever frame you happened to edit last.
- **C7.** Three eyedroppers in the conversion: film base, black and white. The film-base eyedropper shows the whole scan, so you can click the border even after trimming. If a point can't be black or white, the click is refused with a message. For grey, use Levels' grey eyedropper or Colour Balance.
- **C8.** When no border is found, the editor uses the roll's base, or else makes an estimate. The app remembers that the base was estimated, so the reminder to pick it properly stays until you do.
- **C9.** While Auto works the photo shows "Working out the conversion…" rather than flashing the orange negative.
- **C10.** Auto's result is where the photo starts: Undo doesn't take you back to the negative. Edits wait the moment it takes.
- **C11.** Auto sets the film base and the black and white points. Pressing Auto again keeps your exposure, contrast and balance. **Reset** gives plain defaults but keeps the film base and trim. The panel's on/off switch shows the raw negative.
- **C12.** Holding `\` for "before" keeps the conversion: "before" is the converted photo with no tone tools, not an orange negative.
- **C13.** Two kinds of saved setting: film stock (no base) and film base (one roll's). Neither includes the trim.
- **C14.** In the thumbnail strip, a raw negative that hasn't been converted yet shows as a negative, marked. Once converted, it shows converted.
- **C15.** Exposure goes from −3 to +3 stops. Contrast and the balance sliders go from −100 to +100.
- **C16.** The curve you set on your raw sample while it showed as a negative is kept. Clear it yourself if you don't want it.
- **C17.** Opening a raw negative saves Auto's result in its (hidden) edits file, so the numbers never change on a later open.
- **C18.** Saved settings with no conversion in them stay in the old format, so the PC can still read them before it's updated.

## What happens next

1. You read this.
2. Building starts with step 1. The outside reviewer's next look is at the step 9 milestone.
