# PhotoEditor: where we've got to (plain English)

**What we're building:** a photo editing app for your Mac and your Windows PC that does everything
you used Photoshop for with your film scans, so you never need the subscription again.
The most important part is making dust and scratches disappear invisibly.

## What you've told me
- Your scans come off the **Epson V600** already as positives. Later you might switch to **camera scanning**
  and want to convert negatives yourself, so the app will be built so that can be added.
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
  Files with no profile are treated as sRGB, and the app tells you.
- **Opening files:** TIFF only (and camera RAW later). The app won't open JPGs, because you always scan or shoot to TIFF.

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
1. Basics: open, view, undo, save edits, export
2. Levels, Curves, Saturation/Vibrance
3. Healing brush with grain matching, plus the automatic quality test
4. Automatic dust finding, hair and scratch tools
5. Newton rings tool
6. Crop, rotate, sharpen, resize
7. Polish the look and make proper installers

Later: negative conversion, camera RAW, infrared dust layer, per-colour saturation.

## Your computers
- **Mac:** MacBook Pro with an M1 Pro chip and 32 GB memory. Plenty powerful.
- **Windows PC:** ASUS VivoBook Flip 14 laptop with an AMD Ryzen 5 chip, 8 GB memory and built-in graphics.
  It's fine for everyday use but much tighter than the Mac, so the app must be careful with memory when
  opening big medium-format scans. We'll test speed on this laptop, not just the Mac.

## What your existing scans told us (9 Nov 2026)
- You scan with **SilverFast**, not Epson's own software. That's good news: SilverFast can save the scanner's
  **infrared dust layer**, which makes finding dust far more reliable on colour film. Your current scans don't
  include it (it's a scan setting), so we need to decide whether the app should use it.
- Your scans are **8-bit** colour TIFFs in the **Adobe RGB** colour space. The app will open these, and 16-bit ones too.
- They're all **colour 35mm**. There's **no black & white or medium format** yet, so those still need scanning.

## Still to do in the design session
1. Decide whether to use SilverFast's infrared dust layer.
2. Collecting a few of your real scans to test with.

## Test scans (11 Nov 2026)
- The `samples` folder is ready, with four folders: `35mm-colour`, `35mm-bw`, `120-colour`, `120-bw`.
- Most useful: untouched scans straight from SilverFast with dust, hairs, scratches or Newton rings.
- Edited clean scans are welcome. Put **"edited"** in the filename.
Nothing has been built yet. Once the design is finished and you've approved it, building starts.

## Where we stopped (9 Nov 2026)
**On your Windows PC:**
1. ~~Tell Claude the PC's details.~~ Done.
2. Pick 6–10 untouched scans: clean colour, dusty colour, black & white with dust/hairs, a scratched one,
   one with Newton rings if you have it, and at least one 35mm and one medium format.
3. Copy those scans to the Mac, into the `samples` folder in this project (USB stick or OneDrive is fine).

**Then on the Mac:** Claude checks the scans, writes the final design for you to approve, and building begins.
