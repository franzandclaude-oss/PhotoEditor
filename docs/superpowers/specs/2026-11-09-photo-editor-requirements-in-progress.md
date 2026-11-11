# PhotoEditor: Requirements (design session in progress)

**Status:** Requirements gathering **complete** (all open questions decided, test samples collected and surveyed, 2026-11-11). **Next: write the final design spec for user approval.** Not yet an approved design. No code written.
**Date:** 2026-11-09 (last updated 2026-11-11)
**Plain-English version:** `2026-11-09-photo-editor-requirements-in-progress-PLAIN.md`

## Goal
Standalone desktop photo editor for **Mac and Windows** that fully replaces the user's
Photoshop subscription for editing film scans. Healing quality is the top priority.

## Decisions so far

| # | Topic | Decision |
|---|-------|----------|
| 1 | Input state | Today scans arrive as **8-bit positives** (inverted by SilverFast). **Decided 2026-11-11 (option "B in two steps"):** (1) the user keeps scanning as now while the early stages are built; (2) **negative conversion becomes build stage 3**, and once it works on the HDRi test file the user switches all new scans to **SilverFast 64 Bit HDRi RAW** (colour) / **16 Bit HDR RAW** (B&W): 16-bit linear raw negatives, plus IR for colour. Conversion must handle C-41 colour (orange-mask removal, per-channel balance, film-stock adjustment) and B&W negatives. Slide film raw is already positive. The same conversion later serves camera scanning. |
| 2 | Film type | **Colour and B&W.** |
| 3 | Formats | **35mm and medium format** (120/620/127). |
| 4 | Capture | **Epson V600** flatbed for now, scanned with **SilverFast 9.2** (not Epson Scan; confirmed from existing scans 2026-11-09, see *Sample scan findings*). **Future: camera scanning**, so the input layer must not be TIFF-only (camera RAW/DNG later), and that pairs with the future negative-inversion work. |
| 5 | Healing workflow | **Both** auto dust detection (with review overlay and per-fix undo) **and** a manual healing brush, chosen per photo. |
| 6 | Infrared (ICE) | V600 has Digital ICE, but Epson Scan does not export the IR channel. **Primary dust detection must work from image data alone** (required for B&W anyway). Optional future: read the IR channel from VueScan/SilverFast 64-bit RGBI TIFFs. **Update 2026-11-09:** the user already scans with SilverFast, so IR is reachable by changing scan settings (64-bit HDRi/RGBI output) rather than changing software; existing scans are 8-bit RGB with no IR. **Decided 2026-11-11: IR is an optional input, used in the auto-dust stage (stage 5 after the build-order revision in #19).** Image-only detection remains primary and must stand alone (traditional silver B&W and Kodachrome are IR-opaque). When a SilverFast 64-bit HDRi RGBI TIFF is opened, its IR channel is used as a defect map for **detection only**: our own healing does the repair and the user reviews every fix (no destructive in-scanner iSRD). **Format confirmed by the test scan:** SilverFast stores IR as a **separate 16-bit greyscale page** (page 3) pixel-aligned with the RGB page, not as a 4th channel. The stage 1 TIFF reader must read multi-page files: pick the full-res RGB page, skip the thumbnail, and keep the IR page available. Prerequisites: the user checks that their SilverFast edition offers 64-bit HDRi output, then supplies one dusty colour test frame scanned that way. |
| 7 | Workflow | **One photo at a time.** No batch/sync for now. |
| 8 | Originals | **Non-destructive.** Original never modified; edits (including individual heal spots) stored in a sidecar and fully re-editable; export produces new files. |
| 9 | Levels | Master + **per-channel R/G/B** levels + **black/white/grey eyedroppers**. |
| 10 | Saturation | **Saturation + Vibrance** (skin-tone protecting). HSL deferred. |
| 11 | Output | **16-bit TIFF** (print, archive) and **JPEG** (web/phone). |
| 12 | Other tools | **Crop / rotate / straighten**, **sharpening**, **curves (full-featured, heavily used)**, **resize** for web/print. |
| 13 | Damage types | **Dust**, **hairs/fibres**, **scratches** (long linear), **Newton rings**. User accepts that Newton rings can be reduced but not perfectly removed. |
| 15 | Technology | **Rust end to end.** Shared Rust image engine plus a Rust GPU-rendered UI (custom-drawn, e.g. egui/wgpu: Metal on Mac, DirectX/Vulkan on Windows). Rejected: Tauri (web UI; WebKit/WebView2 inconsistencies, IPC overhead for large images) and C++/Qt (memory-safety risk, harder to review). Accepted trade-off: custom, non-native look. |
| 16 | Layout | Standard photo-editor layout to start: image centre (zoom/pan/before-after), adjustment panel right (histogram, levels, curves, saturation, sharpen…), toolbar bottom. Look to be refined after the first build. |
| 17 | Healing method | Healing brush (user-picked source; texture from source + gradient-domain/Poisson tone matching), spot healing (auto source), patch-based content-aware fill (PatchMatch-style) for larger areas, plus a **film-grain matching** step. **No generative/AI fill** (must not invent detail). |
| 18 | Healing quality bar | User's eye at 100% zoom is the final judge **plus** an automated regression harness: synthetic dust/hairs/scratches applied to clean regions of real scans, healed, and scored against the untouched original (incl. grain statistics), tracked over time. |
| 19 | Build order | **Revised 2026-11-11:** 1 Foundation (16-bit TIFF I/O incl. multi-page/IR page and linear untagged raw data, viewer, undo, sidecar, export, colour management, Mac+Win CI) → 2 Tone & colour (histogram, levels, curves, sat/vibrance) → **3 Negative conversion** (C-41 colour + B&W raw negatives from SilverFast HDR/HDRi RAW; after this the user switches to RAW scanning) → 4 Healing I (healing + spot brush, grain matching, quality harness) → 5 Healing II (auto-dust from image + **IR defect map when present**, review overlay, hair tool, scratch tool) → 6 Newton rings → 7 Crop/rotate/straighten, sharpen, resize → 8 Polish (look, installers). Deferred: camera RAW, HSL. |
| 20 | Input formats | **TIFF only** for opening (plus camera RAW/DNG when camera scanning arrives). **No JPEG input**: the user always scans/shoots to TIFF. JPEG remains an **export** format only (#11). Decided 2026-11-11. |
| 21 | Colour spaces | **General ICC colour management** via a CMS library (e.g. lcms2): honour *any* embedded profile rather than special-casing a list. Must cover **Adobe RGB (1998)** and **sRGB** (both in samples), **greyscale** single-channel TIFFs (Gray Gamma 2.2 / Dot Gain; SilverFast's usual B&W output), **ProPhoto RGB**, and Display P3. **Untagged files**: assume sRGB and tell the user. Internal working space: wide-gamut, high-precision float, so edits never clip colour. **Export:** JPEG always sRGB; TIFF keeps the source profile by default, with the option to choose another. Decided 2026-11-11. |
| 14 | Hardware | **Mac:** MacBook Pro, Apple M1 Pro (10-core CPU, 16-core GPU), 32 GB RAM, Retina 3456×2234, macOS 26.5. **Windows PC:** ASUS VivoBook Flip 14 (TP420UA, 2-in-1 touchscreen laptop), AMD Ryzen 5 5500U (6 cores / 12 threads), **8 GB RAM** (2×4 GB DDR4-3200, ~7.4 GB usable), **integrated** AMD Radeon graphics (512 MB reserved, shares system RAM), 1920×1080 display, 256 GB NVMe SSD (~93 GB free), Windows 11 Home 64-bit build 26300. Recorded 2026-11-09. |

## Implied technical requirements
- Full **16-bit pipeline** end to end (no silent 8-bit conversion); high-precision float processing internally. Must also open **8-bit** TIFFs (all current scans are 8-bit) and work on them at full precision internally.
- TIFF input must handle **uncompressed and LZW** (with **predictor 2** horizontal differencing), **strip-per-row and single-huge-strip** layouts (Photoshop writes ~110 MB single strips: stream, don't slurp), **8- and 16-bit**, **RGB and single-channel greyscale**, and **multi-page files** (SilverFast adds a preview thumbnail page, and HDRi RAW adds a separate 16-bit IR page). Pick the full-res image page explicitly.
- Input colour: embedded **Adobe RGB (1998)** (most scans) and **sRGB**; **untagged greyscale** (all SilverFast B&W scans, assume Gray Gamma 2.2); **untagged linear raw negatives** (SilverFast HDR/HDRi RAW: `Silverfast:Negative=Yes`, `Gamma=1` in XMP) routed to negative conversion. Convert correctly to sRGB for JPEG export.
- Must handle large files: a 16-bit medium-format V600 scan can reach several hundred MB uncompressed.
- **Shared cross-platform image engine** with a thin per-OS shell; one codebase for both platforms.
- Colour management: respect embedded ICC profiles; export with correct profiles (sRGB for JPEG).
- Windows builds produced automatically; Windows testing requires the user or their reviewer on a real PC.
- **The Windows PC is the constrained target** (8 GB RAM shared with an integrated GPU). A medium-format 16-bit scan can be several hundred MB, and a 32-bit float working copy roughly 2-4× that, so the engine must be memory-aware: tiled processing, no full-image float copies per edit, compact undo (store parameters/heal-spot data, not pixel snapshots), and GPU textures sized to fit shared memory. Performance must be checked on this machine, not only the Mac.
- Windows display is 1080p (vs. Retina on the Mac): the UI must scale cleanly across DPI.

## Sample scan findings (2026-11-09)
Header survey of the user's existing scans (`Desktop\scans` on the Windows PC: 6 rolls, 175 files, 6.8 GB):
- **Scanner software:** SilverFast 9.2.6 / 9.2.8, not Epson Scan.
- **Format:** 8-bit RGB TIFF, uncompressed or LZW; Adobe RGB (1998) ICC embedded. Resolution tag says 300 dpi (SilverFast output scaling); pixel dimensions (~4500×3000) imply ~3200 dpi scanning.
- **Film:** all **colour 35mm** (Fuji Superia, Harman Phoenix, Color Care, Max Color, Kodak 800 disposable, Kodak Pro 100). **No B&W and no medium format** in this set.
- **Not usable as untouched samples:** 24 files re-saved by Photoshop or Windows Photo Viewer; 3 `_negative` files generated by `tifffile.py` (cyanoneg output, 16-bit sRGB); 8 thumbnail-sized files (~280 px).
- B&W and medium-format samples still need to be scanned or sourced.

## 120 B&W samples (2026-11-11)
- `samples/120-bw/Bentota - Ilforfd HP5_{4,8,11,13}.tif`: SilverFast 9.2.6, untouched, 8-bit greyscale, **no ICC profile**, ~2690×3400 px (≈1200 dpi, about half the resolution of the colour 120 scans), three uncompressed and one LZW + predictor 2.
- Old film: the backing paper stuck and the development is cloudy. Every frame has strong **low-frequency mottling** (blotchy uneven density, roughly 50–300 px blobs) baked into the negative, plus double exposures (`_8`, `_11`). Real dust is light: a few specks and small marks.
- Scanned in India on someone else's scanner, which explains the low resolution. The user will always scan at higher resolution on their own V600.- Test value: medium-format greyscale handling; healing and grain matching on heavy grain over uneven texture; **false-positive check** for auto-dust (mottle must not be flagged as dust). Not suitable as a clean grain reference.

## SilverFast HDRi RAW test (2026-11-11)
- User's SilverFast is **9 SE edition** (`OptionType: SE`, prefs written by 9.2.9). Scan Type options: 48→24 Bit, 16→8 Bit, 16→1 Bit, **48 Bit HDR RAW, 16 Bit HDR RAW, 64 Bit HDRi RAW, 32 Bit HDRi RAW**. **16-bit output exists only as RAW**: there's no processed 16-bit option. Current film settings: 8-bit, HDR off, IR off, auto-USM off for transparency.
- Test file `samples/35mm-colour/64_Bit_HDRi_RAW.tif` (colour negative, 3200 dpi, 119.5 MB):
  - **3-page TIFF, IR is NOT an extra channel**: page 1 = 4569×3018 16-bit RGB, page 2 = 1507×995 16-bit RGB thumbnail, **page 3 = 4569×3018 16-bit greyscale IR**, pixel-aligned with page 1. *This corrects the "4-channel RGBI" assumption in #6.*
  - **Raw negative, linear, no ICC profile**: XMP `Silverfast:Negative=Yes`, `Gamma=1`, `HDRScan=Yes`, `FilmType=<Standard>`. Values are dark and orange-masked (medians R≈3900, G≈1030, B≈260 of 65535). A crude log-density inversion already gives a plausible positive, so negative conversion is required to use these files at all.
  - **IR quality excellent**: clean base ≈ 51,600, defects down to ≈ 18,000. Dust and hairs are sharp dark marks, including many tiny specks barely visible in colour. Faint image bleed-through (~5% of range) and fine horizontal scanner line noise, so detection needs a threshold relative to the local IR base, not a fixed value.
  - Unscanned film border/rebate visible at the frame edges.
  - Size: ~110 MB per 35mm frame, and ~300 MB estimated for 120. Disk on the Windows PC (~93 GB free) is a consideration.

## Still to decide
Nothing open. Both former items are resolved:
1. ~~Whether to make the SilverFast IR channel a first-class input.~~ Decided 2026-11-11: optional, used in stage 5 (see #6), and the user moves to HDRi RAW scanning after stage 3 (see #1).
2. ~~Testing approach / sample scans.~~ Samples collected 2026-11-11 (see *Sample collection*). The detailed test plan (quality harness, which sample tests what) is to be written up in the final design.

## Sample collection (2026-11-11)
- `samples/` created with `35mm-colour/`, `35mm-bw/`, `120-colour/`, `120-bw/` (`120` = any medium format). User is sourcing test scans from an external drive.
- **Untouched SilverFast TIFFs** (dusty, hairs, scratches, Newton rings) are the primary test material. The quality harness takes clean regions from these, so separate untouched "clean" scans are not required.
- The user's clean scans are all Photoshop-edited. They are welcome but must have **`edited` in the filename**: use them for tone/colour reference and as a Photoshop-written-TIFF compatibility test, **never for grain statistics**.
- **Colour samples received 2026-11-11** (header survey):
  - `35mm-colour/64_Bit_HDRi_RAW.tif`: see *SilverFast HDRi RAW test* above.
  - `35mm-colour/Few.tif`, `Lots.tif` (the user may replace these with better full-res scans; not essential): SilverFast 9.2.4, 8-bit RGB, Adobe RGB, untouched. Only ~1500×2280 px (vs ~4500×3000 in the earlier survey), so they're either cropped or scanned at lower dpi (to confirm). `Few.tif` is **LZW with predictor 2** (horizontal differencing), `Lots.tif` uncompressed.
  - `35mm-colour/Edited.tif`: Photoshop 25.5, **16-bit** RGB LZW, Adobe RGB, 3000×2186. The only 16-bit sample.
  - First 120 set (since replaced by the user): SilverFast files there were **two-page TIFFs** (page 2 a ~1090×1380 preview thumbnail), so the reader must pick the full-res image and ignore thumbnails.
- **120 colour samples, second set (2026-11-11)**, checked by header plus downscaled and 100% crop previews:
  - `BAD.tif`: SilverFast 9.2.4, untouched, 8-bit, 5373×6793, **LZW + predictor 2**, one row per strip, Adobe RGB. Smooth foggy gradients covered in **many hairs/fibres and dust specks**. The best healing test so far (hair tool, spot healing, auto-detect). Defects are **bright** on this positive (dark on the negative), so detection must handle bright defects here and dark ones on slide film.
  - `OK_WITH_NEWTON.tif`: re-saved by **Photoshop 25.12** and converted to **sRGB** (the only non-Adobe-RGB sample), 8-bit, 5445×6793, uncompressed single strip. Sunset sky with clear **Newton rings**: irregular rainbow contour bands, ring spacing ~20–40 px, patches several hundred px across, in the upper sky. Light dust only. A good Newton-rings test. Whether it was edited is unknown (the user doesn't remember), so **never use it for grain statistics**.
  - `EDITED.tif`: Photoshop 25.6, 8-bit, 5368×6756, uncompressed single strip, Adobe RGB. A different frame (palm tree), not a before/after of `BAD.tif`. Tone/colour reference only.
  - Photoshop-saved files store the whole image as **one ~110 MB strip**, so the reader must stream it rather than load it in one go on the 8 GB PC. The reader must also accept **sRGB** as well as Adobe RGB input profiles.
  - Memory check: a 120 frame at 16-bit would be ~220 MB, and an RGBA f32 working copy ~590 MB. This confirms the tiled/memory-aware requirement.
- **35mm B&W samples (2026-11-11)**: all **8-bit single-channel greyscale** (photometric = BlackIsZero), 4550×2980 (~3200 dpi), uncompressed, and **no ICC profile at all**. So the untagged-greyscale case is real and needs handling (assume Gray Gamma 2.2 and tell the user).
  - `OK.tif`, `BAD_WITH_NEWTON.tif`: SilverFast 9.2.4, untouched, two-page (page 2 is a 1513×991 thumbnail). Damage includes **long horizontal scratches** running along the film length (in `OK.tif` one dark line shows **light/dark halo edges**, which suggests sharpening, in SilverFast or the scanner, around the defect), **faint grey contour bands** in `BAD_WITH_NEWTON` (Newton rings show as grey in B&W, not rainbow), and scattered dust.
  - `EDITED.tif`: a different frame (portrait), first created 2024-07-10 and re-saved today in Photoshop 28.0, greyscale mode. Despite the name it shows heavy **large irregular pale blotches** (water/drying marks or emulsion damage) and horizontal streaks. Tone reference only, never for grain statistics. **Cause confirmed by user:** a Kodachrome roll home-developed as B&W that dried badly. A **one-off**, so drying marks are **not** added as a damage type (#13). If needed, the planned patch-based content-aware fill (#17) covers them.
  - **Scanner sharpening:** the user probably has sharpening on in SilverFast and will switch it off for future scans. Recommended: sharpen in-app (#12, build stage 7, non-destructive, applied last after healing), because scanner sharpening adds halos around defects that degrade healing. Existing sharpened scans remain valid test material (a harder case).

## Next step (session ended 2026-11-11)
1. ~~Record the PC specs.~~ Done 2026-11-09.
2. ~~Gather and inspect sample scans.~~ Done 2026-11-11: all four `samples/` folders populated and surveyed (on the Windows PC).
3. ~~Decide IR, colour spaces, input formats.~~ Done 2026-11-11 (#6, #20, #21; build order revised in #19).
4. **Next session: write the final design spec** (consolidating this document: architecture, file handling, colour pipeline, negative conversion, healing, test plan), get user approval, then write the stage 1 implementation plan. The user asked for the design **not** to be started in the 2026-11-11 session.
- Note: `samples/` is gitignored and currently exists **only on the Windows PC** (`C:\Users\steve\Desktop\Claude\PhotoEditor\samples`). If working on the Mac, copy it over first (USB/OneDrive).
- Optional, any time: the user may replace `35mm-colour/Few.tif` and `Lots.tif` with full-res untouched scans.
