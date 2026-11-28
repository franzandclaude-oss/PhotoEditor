# Stage 3: Turning raw negatives into photos (plain English)

This is the plain-English version of `2026-11-28-stage-3-negative-conversion.md`.

## What stage 3 is for

Today a SilverFast **HDRi RAW** scan of a negative opens as an orange negative. After stage 3 it opens as a proper positive photo, with the film border trimmed off, close to what SilverFast would have made. You can then adjust it by hand until it matches or beats SilverFast.

**Stage 3 is done when** one frame, scanned both ways (an 8-bit SilverFast positive and an HDRi RAW), comes out of the editor at least as good as SilverFast's version, in your judgement. At that point you can switch all new scanning to RAW.

## How it works, in one paragraph

The editor reads the clear film at the edge of the frame (the "film base", the orange mask) and divides it out. It then works out how dense each part of the negative is, colour by colour. It sets where black and where white fall in each colour separately, which is what makes greys come out grey. Then it turns the negative into a positive with a curve like a print's, which you can brighten (exposure) or make punchier (contrast). Everything after that (Levels, Curves, Colour Balance and the rest) is stage 2's tools, working as they do now. **Auto** does all of this once, when the photo is first opened. After that, nothing changes by itself.

## What you'll see

- **A new Negative Conversion panel** under Film Setup, for raw negatives only. It has:
  - the film base, with an eyedropper to pick it;
  - an **Auto** button;
  - **Exposure** and **Contrast**;
  - **Shadows** and **Highlights** balance for red, green and blue.
  - **Black** and **White** eyedroppers.
  - **Trim…**, to adjust the border trim on the photo by dragging its edges.
- **Film Setup gets Redscale and Cross-processed** tick boxes beside Souped (as agreed on 27 November). If any of the three is ticked, Auto is not run when the photo opens, so the film's colours are kept, and a notice says why.
- **Saved settings** gain a "Negative conversion" group. This is how you make a **film stock**: convert one good frame, save its conversion, and use it for the rest of the roll. "Copy from previous photo" carries it too.
- Black-and-white negatives work the same way, on their one channel.

## The order of work

1. **The Mac speed job left over from stage 2** (the outside reviewer's suggestion). Measure first; only keep a change if the picture stays exactly the same.
2. to 9. **The engine first, then speed, before any panel**, as in stage 2. The milestone at the end of this part: on both machines, you open the HDRi RAW sample and see a positive in under 6 seconds on the laptop, try Souped on a copy, export, reopen, and say whether Auto alone is a fair start.
3. 10 to 14. **The panel, the eyedroppers, the trim on the photo, film stocks**, then before/after, a shortcut and the notices.
4. 15 and 16. **Your scans**: black-and-white RAW, then the benchmark frame (a small tool measures how close we are to SilverFast, and your eye decides), the cross-processed scan and a souped RAW if you have one.
5. 17. **Checks on both machines, speed on the laptop, then the reviews and your decision.**

## The scans this needs from you, and when

None to start. Everything up to step 15 runs on test negatives the program makes itself, plus the one HDRi RAW sample you already have.

- **A black-and-white 16-bit HDR RAW:** needed at step 15.
- **The same frame as 8-bit SilverFast and as HDRi RAW:** needed at step 16 (this is how stage 3 is judged).
- **A cross-processed scan** (any kind for now), and **a souped RAW** if you have one: step 16.

Copy them into `samples/` on both machines (it isn't stored on GitHub).

## Choices made so building can start (you can change any of them)

- **C1.** Temperature and tint stay in Colour Balance, right below. There isn't a second pair in the conversion panel.
- **C2.** The converted photo's colours are treated like your raw slides' (Adobe RGB).
- **C3.** The "print" curve has a soft toe into black. Its default contrast is set once your benchmark frame arrives, by eye.
- **C4.** Auto puts black and white just inside the darkest and brightest 0.1 % of each colour in the picture, ignoring the border. Also fine-tuned on the benchmark frame.
- **C5.** The border trim is for raw scans only. Ordinary (developed) scans get proper cropping in stage 7.
- **C6.** Souped, redscaled or cross-processed: the orange mask is still removed, but nothing else is automatic. The photo starts from the last conversion you set in that folder (the roll), or else from plain defaults.
- **C7.** Three eyedroppers in the conversion: film base, black, white. For grey, use Levels' grey eyedropper or Colour Balance.
- **C8.** Your HDRi sample has almost no film border. When none is found, the editor uses the roll's last film base, or else makes an estimate. A notice then asks you to pick the base with the eyedropper.
- **C9.** While Auto works (well under a second) the photo shows "Working out the conversion…" rather than flashing the orange negative.
- **C10.** Auto's result is where the photo starts: Undo doesn't take you back to the negative.
- **C11.** Auto sets the film base and the black and white points. It puts exposure, contrast and the balance sliders back to zero. **Reset** gives plain defaults but keeps the film base. The panel's on/off switch shows the raw negative.
- **C12.** Holding `\` for "before" keeps the conversion: "before" is the converted photo with no tone tools, not an orange negative.
- **C13.** A film stock keeps the film base, but never the trim (each frame has its own).
- **C14.** In the thumbnail strip, a raw negative you've never opened shows as a negative. Once opened, it shows converted.
- **C15.** Exposure goes from −3 to +3 stops. Contrast and the balance sliders go from −100 to +100.

## What happens next

1. You read this and say if any choice should change.
2. An in-house review of the plan, then the outside review, as for stage 2.
3. Then building starts with step 1.
