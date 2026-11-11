# PhotoEditor: where we've got to (plain English)

**Update 11 Nov 2026:** the final design is now written. Read `2026-11-11-photo-editor-design-PLAIN.md` instead; this page is kept as the history of what you decided.

**What we're building:** a photo editing app for your Mac and your Windows PC that does everything
you used Photoshop for with your film scans, so you never need the subscription again.
The most important part is making dust and scratches disappear invisibly.

## What you've told me
- You scan on the **Epson V600** with **SilverFast**. Today the scans come out already as positives. Once the app can
  convert negatives itself (stage 3), you'll switch to 16-bit RAW scans (see *How you'll scan*). The same conversion
  will later work for **camera scanning**.
- **Colour and black & white**, **35mm and medium format**.
- **Dust fixing:** the app can find and fix dust automatically (you check its work and undo anything you don't like),
  or you can fix spots by hand with a brush. You choose per photo.
- **Damage to handle:** dust, hairs, scratches and Newton rings (reduced as much as possible; not perfect).
- You edit **one photo at a time**.
- **Your original scan is never changed.** Edits are saved alongside it, so you can reopen and tweak anything later.
  When you're happy, you export a finished copy.
- **Tools:** Levels (with colour controls and click-to-fix eyedroppers), Curves (a proper full version),
  Saturation and Vibrance, Crop/Rotate/Straighten, Sharpening and Resize.
- **Exports:** full-quality TIFF for printing and archiving; JPEG for sharing.
- **Colour spaces:** the app reads whatever colour profile is in the file (Adobe RGB, sRGB, greyscale black & white,
  ProPhoto and others), so colours always look right. JPEG exports are always sRGB; TIFF exports keep the original's colour space.
  Files with no profile get a sensible standard (your black & white scans have none), and the app tells you.
- **You soup film** (soak it in liquids before developing), mostly colour, sometimes black & white, and get every kind of effect.
  The app must **never "fix" soup effects**. A **"souped film" setting** makes dust finding much more cautious, and on colour
  scans the infrared layer tells real dust (on the surface) apart from soup effects (in the film). Negative conversion
  won't automatically correct away the soup's colour shifts.
- **Sharpening** is done in the app, at the end. Switch it off in SilverFast for future scans so healing works better.
- **Opening files:** TIFF only (and camera RAW later). The app won't open JPGs, because you always scan or shoot to TIFF.

## Extra features (added 11 Nov 2026)
- **Clone stamp**, alongside the healing tools.
- **Black & white conversion** of colour scans, and **toning** (such as sepia).
- **Versions:** keep more than one edit of the same scan, such as a colour one and a black & white one.
- **Save settings and apply them to another photo**, for example one negative conversion for a whole roll.
- **A strip of thumbnails** for the folder you're working in, with next and previous.
- **Printing from the app**, like any normal app: the usual print window, any printer, any paper size (mostly A4),
  on both the Mac and the Windows PC. For photo prints and for cyanotype negatives on film, including printing with
  **no colour adjustment**, which your cyanoneg calibration depends on.
- **Cyanotype negatives:** first the app exports a file ready for cyanoneg (no more resizing in Photoshop). Later the app
  makes the negative itself from your cyanoneg profile. Calibrating a new paper stays in cyanoneg.
- **Optional details saved inside exported files:** film, camera, location and copyright. Nothing is ever drawn on the
  picture. The app offers to fill these in from the filename.
- Also included: flip and mirror, colour balance, a "don't touch" brush for dust finding, trimming the film border, Photoshop-style shortcuts.
- Not included: white borders, visible watermarks, touch or pen control, scanning from the app, grain reduction, lens correction.

## How it will be built (decided)
- Written in **Rust**, a modern language built for speed and avoiding crashes.
- The app draws its own screen using the graphics chip. That's fastest for big scans and it looks the same on Mac and Windows.
  It has its own style (like Lightroom) rather than the standard Mac look.

## Look and healing (decided)
- Starts with a standard layout: photo in the middle, adjustments on the right, tools along the bottom. We change the look once you can see it.
- Healing works like Photoshop's proven tools (healing brush, spot healing, content-aware), **plus** a step that matches the film grain
  so repairs don't look smooth. No AI that invents detail.
- Quality is judged by **your eye at 100% zoom**, plus an **automatic test** that adds fake dust to clean scans, heals it, and checks the result.

## Build order (decided)
1. Basics: open, view, thumbnail strip, undo, save edits and versions, export (with optional details, and a cyanoneg-ready file)
2. Levels, Curves, Saturation/Vibrance, colour balance, black & white conversion, toning, reusing settings
3. **Negative conversion**: turning SilverFast's raw 16-bit negatives (colour and black & white) into positives
4. Healing brush and clone stamp with grain matching, plus the automatic quality test
5. Automatic dust finding (using SilverFast's infrared dust layer when a scan has one), souped film setting, hair and scratch tools
6. Newton rings tool
7. Crop, rotate, flip, sharpen, resize
8. **Printing**
9. **Cyanotype negatives** made in the app from your cyanoneg profile
10. Polish the look and make proper installers

Later: camera RAW, per-colour saturation.

## How you'll scan (decided 11 Nov 2026)
1. **For now:** keep scanning exactly as you do (SilverFast makes the positive, 8-bit).
2. **Once negative conversion works (stage 3):** switch new scans to **64 Bit HDRi RAW** for colour and **16 Bit HDR RAW**
   for black & white. You get full 16-bit quality, the best possible originals to keep, and the infrared dust layer on every colour scan.
   Files are bigger (about 120 MB per 35mm frame, about 300 MB for medium format).

## Infrared dust layer (decided 11 Nov 2026)
- The app finds dust from the photo itself, so it always works, including on traditional black & white, where infrared can't help.
- If a colour scan includes SilverFast's infrared layer, the app uses it to find dust far more reliably.
  It's only used to *find* damage: the app does the repair, and you check every fix.
- Your SilverFast (SE edition) has the **64 Bit HDRi RAW** option. The test scan worked, and the infrared layer is excellent:
  dust and hairs show as sharp black marks. The scan comes out as a raw negative, which is why negative conversion moved to stage 3.

## Your computers
- **Mac:** MacBook Pro with an M1 Pro chip and 32 GB memory. Plenty powerful.
- **Windows PC:** ASUS VivoBook Flip 14 laptop with an AMD Ryzen 5 chip, 8 GB memory and built-in graphics.
  It's fine for everyday use but much tighter than the Mac, so the app must be careful with memory when
  opening big medium-format scans. We'll test speed on this laptop, not just the Mac.

## What your existing scans told us (9 Nov 2026)
- You scan with **SilverFast**, not Epson's own software, so the infrared dust layer is available (now decided, see above).
- Your colour scans are **8-bit** TIFFs in **Adobe RGB**. Your black & white scans are **8-bit greyscale** with no colour profile.

## Test scans (collected 11 Nov 2026)
All four folders in `samples` have scans, and Claude has checked every one:

| Folder | What it tests |
|---|---|
| 35mm colour | Dust, a 16-bit edited file, and the 64 Bit HDRi RAW test scan with infrared |
| 35mm black & white | Long scratches, grey Newton rings, drying marks |
| 120 colour | Lots of hairs and dust (`BAD.tif`), and rainbow Newton rings |
| 120 black & white | Cloudy texture, a test that dust finding doesn't mistake it for dust |
| souped colour / souped black & white | Soup effects that must **not** be treated as damage: 3 colour negatives (one redscaled), 3 Provia slides, and a strongly reacted black & white strip |

**What the souped scans showed:** on negatives, real dust always shows up **bright** (it blocks light), while your
soup spots are **dark** and usually soft-edged. So in "souped film" mode the app only looks for bright, sharp marks
and leaves everything else alone. You still review every fix.

**Souped slide film is the exception.** On your Provia slides the soup made thousands of small dark specks that look
just like dust (on slides, dust is dark too). Only the infrared layer can reliably tell them apart. So souped slides
should be scanned with **64 Bit HDRi RAW**, and you can do that as soon as the app can open those files (stage 1),
because raw slide scans are already positives. Without infrared, automatic dust finding on souped slides stays off,
and you fix dust by hand.

**Redscale** (film loaded backwards, like Pokhara) is also part of your work. The app won't "correct" its red look.

- Edited scans have "edited" in the name and are only used as a reference for your look.
- `Few.tif` and `Lots.tif` (35mm colour) are small. Swap them for full-size scans if you like, but it isn't essential.
- The `samples` folder isn't stored with the project, so it **only exists on your Windows PC**. Copy it to the Mac
  (USB stick or OneDrive) before working there.

## Where we stopped (11 Nov 2026)
**All the design questions are answered and the test scans are in.** Nothing has been built yet.

**Next session:** Claude writes the **final design** for you to approve, then a step-by-step plan for stage 1, and building begins.
