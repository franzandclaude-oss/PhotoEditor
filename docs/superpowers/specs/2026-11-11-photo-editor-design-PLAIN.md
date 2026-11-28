# PhotoEditor: the final design (plain English)

**Status:** approved by you on 11 Nov 2026. We went through all 18 decisions below one by one and you agreed each. Nothing has been built yet.
**Date:** 11 Nov 2026
The technical version is `2026-11-11-photo-editor-design.md`. It says the same things in more detail.

## What we're building

A photo editing app for your Mac and your Windows laptop that does everything you use Photoshop for with
your film scans, so you can cancel the subscription.

Three things matter most, in this order:

1. **Invisible repairs.** Dust, hairs, scratches and Newton rings removed so you can't find the repair at 100%, with the film grain intact.
2. **It understands film.** It converts raw negatives, uses the infrared dust layer, and leaves soup, redscale and cross-processing alone.
3. **Your scan is never changed**, and every edit, even a single dust fix, can be reopened and altered later.

## What would count as failure

Even if everything else works, the app has failed if it:

- changes or overwrites an original scan
- invents detail that wasn't in the photo
- "fixes" soup effects, redscale or cross-processing colour
- leaves repairs that look smoother than the grain around them
- quietly lowers quality or guesses colours without telling you
- runs well on the Mac but badly on the laptop

## How a photo flows through the app

1. **Your scan** is opened and never touched.
2. **Repairs** (dust, hairs, scratches, Newton rings) are applied to the scan itself.
3. The scan is **turned into a proper picture**: either its colour profile is read, or, for a raw negative, it's converted to a positive.
4. **Crop and rotate.**
5. **Tone and colour:** colour balance, Levels, Curves, Saturation/Vibrance, black & white, toning.
6. **Resize and sharpen**, then export or print.

What you see on screen at 100% is exactly what gets exported.

## Decisions I made while writing this (all agreed 11 Nov 2026)

You decided the big things in our earlier sessions. These are smaller choices I made to fill the gaps.
Tell me if any are wrong.

1. **Repairs are done on the scan, before anything else.** So if you later change the negative conversion or the curves,
   your dust work stays put. A colour version and a black & white version can share the same dust work.
2. **Each repair is saved two ways:** as instructions (so you can redo or adjust it) and as finished pixels
   (so a repair you approved looks identical forever, on both computers, even after app updates).
3. **One small edits file sits next to each scan**, for example `Roll 14_19.tif.pedit`. It saves itself as you work. *(28 November: the edits files are now hidden, so your folders show only your scans. They are still there, and still travel with the folder.)*
   There's no Save button; **Export** makes finished files. Copy the folder to the other computer and your edits come too.
4. **A new version starts as a copy of the current one**, repairs included, then goes its own way.
5. **Undo works while the photo is open.** After you close and reopen, the undo list is gone, but every edit is still there to change.
6. **Saved settings never include repairs or crop**, only things like negative conversion, curves and colour.
   They're kept in a folder in Documents so you can copy them between computers.
7. **No built-in list of film stocks.** You convert one good frame, save that as (say) "Kodak Gold 200", and reuse it.
   Honest factory-accurate film profiles would need calibration targets we don't have.
8. **Souped, redscaled and cross-processed photos never get automatic colour balancing when opened.** Film Setup has a tick box for each; tick any of them and the editor leaves the colour as the film made it, with a small notice saying why. The Auto button is there if you want it. Souped also makes dust finding extra careful. *(Added 27 November: cross-processed, and a separate box for redscale, so a redscaled roll that isn't souped is protected too.)*
9. **Raw slide scans** are treated as Adobe RGB unless you say otherwise. I'll check this against your first raw slide scan.
10. **"Full Curves" means:** overall and red/green/blue curves, as many points as you like, drag or type exact numbers,
    nudge with arrow keys, click on the photo to put a point on that tone, histogram behind the curve, eyedroppers, save and load curves.
11. **No layers, masks or selections**, and no brightening or darkening just one area. You never asked for these. **Say so if you use them in Photoshop.**
12. **Grain is repaired separately from the picture underneath.** Blending grain is what makes repairs look smooth, so the app
    copies real grain from nearby instead.
13. **Cropping arrives in stage 7.** Until then you can turn a photo by 90°, and from stage 3 the app trims the film border off raw scans,
    but you can't crop freely. **Tell me if you'd rather have crop earlier.**
14. **Printing negatives with "no colour adjustment" is guaranteed on Windows** (where cyanoneg was calibrated). On the Mac
    I'll try, but it stays marked "unverified" until a test print proves it.
15. **Three-colour cyanotype negatives are left out for now**, until that work is finished in cyanoneg.
16. **Speed targets on the laptop:** a 35mm scan opens in under 2 seconds, a big medium-format raw scan in under 6,
    sliders respond smoothly, a dust fix appears in under a third of a second.
17. **Installers won't be "signed"**, so each computer shows a one-time "are you sure?" warning. Signing costs money every year; your choice later.
18. **None of your photos are stored in the project's online code.** The automatic tests use computer-made images.

## The tools

**Tone and colour:** histogram, Levels (your most-used tool, so it sits at the top, right under the histogram; overall and per colour, with eyedroppers), Curves, colour balance, Saturation and Vibrance,
black & white conversion with colour-filter style controls, toning (sepia, selenium, cyanotype blue or your own colour).
Each one has an on/off switch to compare.

**Negative conversion:** finds the film base colour from the border, removes the orange mask, balances the colour layers,
and makes a positive. You get an Auto button, exposure, contrast and colour controls. Nothing ever changes on its own after that.

**Repair by hand:** clone stamp, healing brush (you pick the source), spot healing (the app picks), and content-aware fill for bigger areas.

**Repair automatically:** press "Find dust". The app marks what it found; you switch any fix off or delete it, at any time.
It uses the infrared layer when the scan has one.

**Souped film setting:**

| Your film | What dust finding does |
|---|---|
| Souped colour negative with infrared | Trusts infrared first |
| Souped negative without infrared | Only looks for bright, sharp marks; ignores anything dark or soft |
| Souped slide with infrared | Infrared only |
| Souped slide without infrared | Switched off. You repair by hand |

There's also a **"don't touch" brush** to paint areas dust finding must ignore.

**Hair tool and scratch tool:** drag along a hair or mark the ends of a scratch, and the app follows and repairs it.

**Newton rings:** paint over them and set a strength. It reduces them; it won't fully remove them. This is the least certain part,
so I'll experiment on your two Newton samples before committing to a method.

**Finishing:** crop, straighten, rotate, flip, sharpen (always last), resize.

**Export:** 16-bit TIFF or JPEG, at original size or resized, with a ready-made **"For cyanoneg"** setting.
Optional film, camera, location and copyright details are saved inside the file (never drawn on the picture), suggested from the filename for you to confirm.

**Printing:** a page preview, then your normal print window. Any printer, any paper. Three colour choices:
the app manages colour, the printer manages colour, or no colour adjustment (for cyanotype negatives).

## How we'll know the repairs are good enough

- **Your eye at 100%** is the final judge, at the end of every stage, on both computers.
- **An automatic test** adds fake dust, hairs and scratches to clean parts of your scans, repairs them, and scores the result
  against the untouched original: is the content right, does the grain match, is there a visible edge, and does it still hold up
  under a harsh contrast curve. The scores are recorded every time the code changes, so the app can't quietly get worse.
- It also checks that dust finding **leaves your soup effects and cloudy film alone**.

## Build order

Each stage ends with a working app on both computers for you to try.

| # | Stage | You can then… |
|---|---|---|
| 1 | Basics | Open any scan, zoom around, flip through a folder, keep versions, export, and send a file to cyanoneg without Photoshop |
| 2 | Tone and colour | Fully edit an ordinary scan's tone and colour |
| 3 | Negative conversion | **Switch to 16-bit RAW scanning** |
| 4 | Repair by hand | Heal and clone with grain matching |
| 5 | Automatic dust | Find dust automatically, use infrared, souped setting, hair and scratch tools |
| 6 | Newton rings | Reduce Newton rings |
| 7 | Finishing | Crop, straighten, sharpen. Photoshop no longer needed for editing |
| 8 | Printing | Print photos and negatives |
| 9 | Cyanotype negatives | Make the negative in the app from your cyanoneg profile |
| 10 | Polish | Refine the look, install like a normal app, **cancel the subscription** |

Later: camera RAW, per-colour saturation, three-colour cyanotype negatives.

## Biggest risks

- **Repair quality on grainy film.** It's the top priority and the hardest part. That's why the automatic test starts on day one of stage 4.
- **The laptop's 8 GB of memory.** The whole app is designed around it and measured there every stage.
- **Printing with no colour adjustment.** Tested by printing cyanoneg's step wedge from the app and from Photoshop and comparing.
- **Newton rings.** No proven method exists; expect "better", not "gone".

## Still useful from you (none of it blocks the start)

- One colour negative frame scanned both ways: your usual 8-bit SilverFast positive **and** 64 Bit HDRi RAW. This is the test for stage 3.
- One black & white frame as 16 Bit HDR RAW.
- One souped slide as 64 Bit HDRi RAW.
- One cross-processed scan (any kind for now; a RAW one once you scan RAW).

## What happens next

1. You read this and tell me what to change, especially in the list of decisions above.
2. Once you approve, I write the step-by-step plan for stage 1.
3. Building starts.
