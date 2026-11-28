# PhotoEditor: Final Design and Technical Plan

**Status:** **Approved by the user 2026-11-11.** All 18 calls in section 17 were reviewed one by one and confirmed as written (crop stays at stage 7; the user always edits the whole frame; cyanotype negatives are printed from the Windows laptop). No code written.
**Date:** 2026-11-11
**Amended 2026-11-12** after the independent review (`docs/Reviews/PhotoEditor-production-readiness-review.md`): sections 4.3 and 4.4 (tile borders, bounded background work), 5.1 (scan fingerprint, safe saving) and 5.2 (which heals are re-baked). Amended again the same day after the round 2 review (`docs/Reviews/PhotoEditor-production-readiness-review-round-2.md`): the same sections, wording marked R2. None of the 18 approved calls changed.
**Plain-English version:** `2026-11-11-photo-editor-design-PLAIN.md`
**Source of decisions:** `2026-11-09-photo-editor-requirements-in-progress.md` (decisions #1–#25, sample findings). That document stays as the record of *why*; this one is what gets built. Where they disagree, this one wins.

**How to read this:** anything the user decided is stated plainly. Anything marked **(call)** is a choice made while writing this design that the user has not explicitly agreed to; all of them are collected in section 17 for review.

---

## 1. Intent

A standalone desktop photo editor for **Mac and Windows** that fully replaces the user's Photoshop subscription for editing film scans. The user shoots colour and B&W film in 35mm and medium format, scans on an Epson V600 with SilverFast, soups film on purpose, prints on an inkjet, and makes cyanotype negatives.

What makes it special, in priority order:

1. **Invisible healing.** Dust, hairs, scratches and Newton rings removed so that the repair cannot be found at 100% zoom, with film grain intact.
2. **It knows film.** Raw negative conversion, the infrared dust layer, souped, redscaled and cross-processed film treated as intended rather than as faults.
3. **The original is never touched**, and every edit, down to a single heal spot, can be reopened and changed.

## 2. Goals, non-goals, anti-goals

**Goals**
- Everything the user currently does in Photoshop for film scans: tone and colour, healing, crop/rotate, sharpen, resize, export, print.
- Identical behaviour and results on the Mac (M1 Pro, 32 GB) and the Windows laptop (Ryzen 5 5500U, 8 GB, integrated graphics). **The Windows laptop is the performance target.**
- A full 16-bit path from scan to export, with no hidden 8-bit step.
- A measured healing quality bar, tracked over time, alongside the user's eye.

**Non-goals** (not built; revisit only if asked)
- Batch editing or syncing across many photos (settings can be saved and applied one photo at a time).
- JPEG or other non-TIFF input. Camera RAW/DNG is deferred, but the input layer leaves room for it.
- HSL per-colour controls (deferred), noise/grain reduction, lens or vignette correction.
- Layers, masks, selections, local tone adjustments, text. **(call)** These were never asked for; listed so their absence is deliberate.
- Scanning from the app, touch or pen input, white borders, visible watermarks.
- A catalogue or library database. The folder on disk is the only organisation.

**Anti-goals** (the app is a failure if it does any of these, even if everything else works)
- Modifies or overwrites an original scan.
- Invents image detail (no generative or AI fill).
- "Repairs" or neutralises soup effects, redscale or cross-processing colour, or other intended film character.
- Leaves a heal that is smoother than the surrounding grain.
- Silently reduces bit depth, clips colour, or guesses a colour space without telling the user.
- Works well on the Mac but is unusable on the 8 GB laptop.

## 3. Constraints

- **Technology (decided):** Rust end to end; one shared engine; a custom GPU-drawn UI (egui on wgpu: Metal on Mac, DirectX 12/Vulkan on Windows). Non-native look is accepted.
- **Memory:** 8 GB shared with the integrated GPU on the Windows laptop. A 120 frame as 64 Bit HDRi RAW is about 300 MB on disk; a full-image float copy of it would be about 590 MB. No design may depend on holding full-image float copies.
- **Image sizes:** up to about 5,500 × 6,800 px routinely; one stress sample is 23,651 px wide, beyond the 16,384 px GPU texture limit, so the viewer must tile.
- **Files in the wild:** see section 6.1 for the exact TIFF variants found in the samples.
- **One developer, built by Billy in stages**, each stage reviewed by the user on both machines. Windows testing needs the real laptop.
- **Licences:** permissive only. No GPL, LGPL or MPL dependencies. **(call)** The exact allow-list (MIT, Apache, BSD, zlib and the similar permissive licences carried by the JPEG writer and the UI toolkit's bundled fonts) is in the stage 1 plan and checked automatically.

## 4. Architecture

### 4.1 Shape

A Cargo workspace. The engine has no knowledge of the UI or the GPU, so every pixel result can be produced and tested headlessly.

| Crate | Responsibility | May depend on |
|---|---|---|
| `pe-io` | TIFF read (all variants in 6.1) and write, JPEG write, ICC extraction/embedding, XMP/EXIF read and write | none of the others |
| `pe-color` | ICC transforms (wraps lcms2), working space, display and output transforms | none |
| `pe-engine` | Edit document, pipeline, tiles and pyramid, tile cache, all tone/colour/geometry operations, negative conversion, export rendering | `pe-io`, `pe-color` |
| `pe-heal` | Clone, heal, spot heal, content-aware fill, grain model, defect detection (image and IR), hair/scratch/Newton tools | `pe-engine` types only |
| `pe-sidecar` | Sidecar file format, versions, presets, migration | `pe-engine` types |
| `pe-print` | OS print dialog and submission, per-OS code behind one interface | `pe-color` |
| `pe-app` | The window, panels, tools, shortcuts, thumbnail strip, undo stack; turns user actions into edit-document changes | all |
| `pe-harness` | Command-line healing quality harness and sample-based checks | engine, heal, io |

Crate names and the exact split are the builder's to adjust; the rule that matters is **engine and healing never depend on the UI**.

### 4.2 The pipeline

One fixed order, for preview and export alike. The same CPU code produces both, so what is seen at 100% is what is exported. **(call: CPU-only pixel pipeline; the GPU only displays finished tiles. One implementation means preview and export cannot drift apart, and the screen only ever needs a screenful of pixels.)**

```
 Scan file (never modified)
   │  decode once, keep in memory at its own bit depth (8 or 16), in tiles, plus a pyramid of half-size levels
   ▼
 [A] SCAN SPACE  (the scan's own values)
   1. Heal layer        replacement pixels from clone / heal / spot / fill / auto-dust / hair / scratch
   2. Newton rings      masked reduction
   ▼
 [B] INPUT TRANSFORM  → working space
   3a. Developed scan:  ICC profile → working space
   3b. Raw negative:    negative conversion → working space
   3c. Raw slide:       assumed input profile → working space
   ▼
 [C] WORKING SPACE  (linear, wide gamut, 32-bit float, unbounded)
   4. Geometry          trim border, crop, rotate 90°, flip, straighten
   5. Colour balance    temperature / tint
   6. Levels            master + R/G/B, eyedroppers
   7. Curves            master + R/G/B
   8. Saturation / Vibrance
   9. B&W conversion, then toning
   ▼
 [D] OUTPUT
   10. Resize           (export and print only)
   11. Sharpen          (applied last)
   12. Convert to destination profile (screen, file or printer), dither, quantise
```

Key consequences:

- **Healing happens in scan space, upstream of everything. (call)** Dust belongs to the scan, not to an interpretation of it. A heal is therefore unaffected by later changes to negative conversion, curves or colour, never needs recomputing when those change, and one set of heals serves both a colour and a B&W rendering. For linear raw files the healing maths runs on log-encoded values (density), where film grain and illumination behave additively; for developed scans it runs on the file's own encoded values.
- The user always *looks at* the final result while healing; only the arithmetic happens upstream.
- Because a later strong curve can expose a heal that looked fine under a gentle one, the quality harness scores heals under a contrast-stress view as well (section 12.2).
- Tools that are tone-shaped (levels, curves, histogram, eyedroppers) present and compute in a **perceptual encoding** of the working space (sRGB tone curve on the working primaries) so that they feel like Photoshop's; storage stays linear. This is the same arrangement Lightroom uses. **(call)**
- Greyscale scans stay **single-channel** all the way through (a third of the memory) and only become three-channel at toning or at output. Colour-only controls are hidden for them.

### 4.3 Tiles, pyramid, cache

- The decoded scan is held at native depth in 512 px tiles **(call)** with a pyramid of half-size levels, built once on open (downsampled in linear light). A 120 HDRi RAW costs about 300 MB + 100 MB pyramid + the IR page.
- The pipeline is evaluated **only for the tiles on screen at the pyramid level matching the zoom**. Fit-to-window on the laptop is about 2 megapixels regardless of scan size.
- Float results live in a tile cache with a fixed byte budget, chosen from installed RAM (about 1 GB on the 8 GB laptop, more on the Mac). Caches sit after stage [A] (survives all tone edits) and after stage [B] (survives all tone edits except conversion changes).
- GPU: finished 8-bit display tiles are uploaded as separate textures, with a texture budget sized to shared memory. Never one texture for the whole image. Each tile texture carries a one-pixel border of its neighbours' pixels so that filtering below 100% is seamless across tile edges. *(Amended 2026-11-12, finding M2.)*
- Below 100% zoom, operations with a spatial footprint (sharpening, Newton rings, grain) are approximate. **100% is exact**, and the UI says so where it matters (sharpening).
- Export and print run the same pipeline tile by tile at full resolution, streaming rows to the encoder. No full-image float buffer exists at any point.

### 4.4 Threads

The UI thread never does pixel work or file I/O. Renders run on a worker pool; every request carries a generation number; stale work is dropped before it runs where possible and its result discarded otherwise. Background work is bounded: one load, one export and one sidecar write at a time, a cap on tiles in flight, and a single memory ledger that counts every whole-image buffer in the process, whoever holds it; nothing is allocated until the ledger grants it. The open photo, a rebuild and an export share one copy of the full-resolution pixels. *(Amended 2026-11-12, findings B1, B6 and R2-B4.)* While a slider moves, the visible tiles re-render from the nearest cache; a coarser pyramid level is shown first if the exact one is not ready.

### 4.5 Edit document and undo

The **edit document** is a small, plain data structure: film setup, conversion parameters, the heal list, Newton regions, geometry, tone and colour parameters, output settings. It holds parameters and heal data, never full images.

- Every user action produces a new edit document; unchanged parts are shared. **Undo/redo** is a list of these, so it costs almost no memory. Slider drags collapse into one undo step.
- Undo history lasts for the session and is not saved. **(call)** Everything remains re-editable after reopening because the document itself is saved in full.
- **Per-fix undo for auto-dust** does not use the undo stack: every heal item has its own on/off and delete, available at any time, in any order.

## 5. Sidecar, versions, presets

### 5.1 Sidecar file

One file next to the scan: `<scan filename>.pedit` (for example `Roll 14_19.tif.pedit`). **(call: single file so that copying a folder between the Mac and the PC by USB or OneDrive just works.)**

It is a zip container holding:

- `edit.json`: format version, a fingerprint of the scan (size, dimensions, hash of a fixed sample of bytes spread through the whole file) to detect a replaced file, the scan's modified time and a whole-file hash (used to settle the case where the sampled fingerprint matches but the modified time does not; until it is settled, or the user decides, the existing edits file is neither overwritten nor used for an export. Accepting edits on a matching fingerprint and modified time is a fast heuristic, not a verification. *Amended after the round 2 review, R2-B5.*), and the list of **versions**.
- `heals/`: baked heal patches (below), stored once and shared between versions that use the same patch.
- `preview.jpg`: a small rendered thumbnail of the current version for the thumbnail strip.

Rules:
- Saved automatically after every committed edit (debounced), written to a temporary file and renamed, with the previous good copy kept as `.pedit.bak`. A file that does not load and validate is never copied into `.pedit.bak`. Saves for one scan are written strictly in the order they were requested, the app owns each save from the instant it is requested until it is on disk, and the window does not close until the last one has landed. If the scan's folder cannot be written, the same save goes to the app's data folder instead. There is no "Save" for edits; **Export** makes finished files.
- The sidecar follows the scan by name. If a scan is renamed or moved without it, the app recognises an orphaned sidecar in the same folder by its fingerprint and offers to re-link it. **(call)**
- If the scan's folder is read-only, the sidecar goes in the app's data folder, keyed by the scan's location and fingerprint (so it belongs to that one file in that one place), and the user is told. *(Detail amended after the round 2 review, R2-M1.)* **(call)**
- The format carries a version number and every release must open every older sidecar.
- **Hidden** *(amended 2026-11-28, Ste: "I just don't like the mess of seeing all the files"; decision 198 in the stage 2 handover)*. Every file of the sidecar family (`.pedit`, `.pedit.bak`, `.pedit.replaced[.n][.bak]`, a save's temporary files) is made with the system's hidden mark (Windows' hidden attribute, the Mac Finder's `UF_HIDDEN` flag); names and place are unchanged, so a copied folder still carries its edits. A mark lost on the way (a Drive zip) is set again when the strip lists the folder. Hiding never stops a save and changes nothing else about the file.

### 5.2 Heals are stored both as instructions and as pixels **(call)**

Each heal item stores:
- **its instructions**: tool, stroke or mask geometry in scan pixel coordinates, source point, settings, origin (manual, auto-image, auto-IR), state (on/off);
- **its baked result**: the replacement pixels for its bounding box, 16-bit, in the scan's own encoding, losslessly compressed.

The instructions keep every heal re-editable (move the source, reshape, re-run). The baked pixels guarantee that **a heal the user approved at 100% looks exactly the same forever**, on either machine and after any app update, and make reopening instant. Dust-sized heals are tiny, so thousands cost a few megabytes.

Heal items are applied in order; a later heal sees the result of earlier ones. Each heal records its **read footprint**: every region it took pixels from (source patch, blending neighbourhood, grain samples), not only the region it wrote. Editing an early heal re-bakes every later heal whose read footprint touches the changed pixels, and then, in turn, every heal that read from those (the dependency is followed all the way down). Overlap of the written areas alone is not enough: a later clone can copy from an edited heal while writing somewhere else entirely. *(Amended 2026-11-12 after the independent review, finding M5.)*

### 5.3 Versions

A scan can have several named versions (for example "Colour" and "B&W"). Each version is a complete, independent edit document including its own heals (decision #23g). A new version starts as a copy of the current one, so existing dust work carries over, and baked patches are shared until they diverge. Export and print act on the current version.

### 5.4 Saved settings (presets)

A preset is a named JSON file of chosen **groups** of settings: negative conversion, colour balance, levels, curves, saturation/vibrance, B&W and toning, sharpening. Heals, Newton regions and geometry are never part of a preset. **(call)**

- "Save settings…" ticks which groups to include; "Apply settings…" applies a preset to the open photo as one undoable step.
- "Copy from previous photo" applies the same groups from the last photo edited in this session, which covers the one-conversion-per-roll case.
- Presets live in a user-visible `PhotoEditor/Presets` folder in the user's documents, so they can be copied between the two machines. **(call)**

## 6. Files and colour

### 6.1 TIFF reading

Must read every variant found in the samples:

| Property | Variants required |
|---|---|
| Bit depth | 8 and 16 |
| Channels | RGB; single-channel greyscale (BlackIsZero) |
| Compression | none; LZW, including predictor 2 |
| Layout | one row per strip; a single strip of 100 MB or more (read by seeking, never by loading the strip whole when uncompressed) |
| Pages | one page; SilverFast two-page (image + thumbnail); HDRi RAW three-page (16-bit RGB, thumbnail, **16-bit greyscale IR**, pixel-aligned with page 1) |
| Colour | embedded ICC (Adobe RGB, sRGB, anything else); untagged greyscale; untagged linear raw |
| Metadata | SilverFast XMP: `Negative`, `Gamma`, `HDRScan`, `FilmType` |

Page selection is explicit: the largest RGB or grey page is the image; a full-size single-channel 16-bit page beside an RGB image is the IR page; smaller pages are thumbnails. Anything unsupported (CMYK, tiled JPEG-in-TIFF, and so on) produces a clear message naming what was found, never a crash.

The reader sits behind an `ImageSource` interface (pages, planes, metadata) so that a camera RAW/DNG reader can be added later without touching the engine.

Library: the `tiff` crate for parsing and LZW, with a direct seek-and-read path for uncompressed strips. **(call; the builder may substitute if it fails the matrix.)**

### 6.2 What kind of file is it?

On first open, the app classifies the scan and fills in the per-photo **Film setup**, which the user can always change:

| Field | Values | Filled from |
|---|---|---|
| Scan type | developed positive / raw negative / raw positive | XMP `Negative` + `Gamma`; else "developed positive" |
| Film | colour negative / B&W negative / slide | channel count, scan type, the last choice used in this folder |
| Souped | yes / no | last choice used in this folder; default no |
| Redscale | yes / no | last choice used in this folder; default no |
| Cross-processed | yes / no | last choice used in this folder; default no |

**Souped, Redscale and Cross-processed** are tick boxes, and more than one can be ticked (a roll can be redscaled and then souped). Any of them means the film's colour is intended: no automatic colour correction on open (section 7), and a notice says why. Souped alone also changes dust detection (section 9.3). Cross-processing either way fits the existing scan types: slide film developed as a negative is a colour negative without the orange mask, and negative film developed as a slide is a positive that needs no conversion. *(Amended 2026-11-27, Ste: cross-processed added, redscale given its own tick box; until now only Souped stopped Auto, so a redscaled roll that was not souped would have been auto-corrected.)*

"Film" matters even for developed positives: it tells dust detection whether dust is **bright** (negative film) or **dark** (slide film).

### 6.3 Colour management

- **CMS:** lcms2, statically linked. **(call: chosen over a pure-Rust CMS because printer profiles and rendering intents must be exactly right.)**
- **Working space:** linear light, ProPhoto (ROMM) primaries, D50 white, 32-bit float, unbounded (values outside 0–1 are kept, not clipped). **(call on the specific primaries; "wide-gamut float" was decided.)**
- **Input:**
  - Embedded profile: honoured, whatever it is.
  - Untagged RGB: assume sRGB and show a notice.
  - Untagged greyscale: assume Gray Gamma 2.2 and show a notice.
  - Raw negative: no profile needed; negative conversion defines the result (section 7).
  - Raw slide (linear, untagged): assume linear data with Adobe RGB primaries by default, with a per-photo choice of input profile so that a scanner calibration profile can be used later. **(call; to be checked against the first souped slide scanned as HDRi RAW.)**
  - The assumed-profile notice is a small, persistent badge on the photo, not a dialog.
- **Display:** the monitor's ICC profile is read from the OS (per monitor, updating when the window moves) and applied when making display tiles; fall back to sRGB if none. On the Mac the drawing surface must be configured so that the OS does not colour-manage the pixels a second time.
- **Output:** JPEG always sRGB. TIFF keeps the source profile by default (raw scans default to Adobe RGB for colour, Gray Gamma 2.2 for B&W **(call)**), with a choice of sRGB, Adobe RGB, ProPhoto, Display P3, Gray Gamma 2.2, or a profile file. Conversion uses relative colorimetric with black-point compensation. All 8-bit output is dithered.

### 6.4 Export

- **TIFF:** 16-bit by default, 8-bit optional; LZW or none; ICC embedded; resolution tag set.
- **JPEG:** 8-bit sRGB, quality slider, ICC embedded.
- **Size:** original pixels, or resize by long edge in pixels, or by print size and ppi. Lanczos resampling in linear light. Output sharpening is applied after the resize.
- **Named export presets**, including a built-in **"For cyanoneg"**: 16-bit TIFF, sRGB embedded, sized by print dimensions at a chosen ppi (default 360, matching cyanoneg's default), resolution tag set, no sharpening by default. This is what removes Photoshop from the cyanotype workflow in stage 1.
- **Metadata (all optional, embedded only, never drawn on the image):** film stock, camera, location, copyright/owner. Written to standard fields where one exists (EXIF/XMP copyright and creator, IPTC location, EXIF camera make/model) and to XMP keywords and description for film stock. The app offers a pre-fill parsed from the filename (pattern `roll - film - camera - place_frame`); because real filenames do not always follow the pattern (some samples omit the camera), the parse is only ever a suggestion the user confirms or edits. Values are remembered per folder.
- Exports go to a folder the user chooses; the app never offers to overwrite the scan and refuses if the target is the scan itself.

## 7. Negative conversion (stage 3)

**Input:** linear 16-bit raw from SilverFast HDR/HDRi RAW (`Negative=Yes`, `Gamma=1`), colour or B&W.

**Method:**
1. **Film base.** Sample the unexposed film (rebate/border) per channel: auto-detected from the frame edges, or picked by the user with an eyedropper, or taken from a preset. Dividing by it removes the orange mask.
2. **Density.** Per channel, `density = −log10(value / base)`.
3. **Channel alignment.** Per-channel black and white points in density, giving neutral balance and contrast across the three dye layers. Set by **Auto** (percentiles of the image area inside the trim, ignoring the border), by eyedroppers, or by hand.
4. **Positive tone.** Invert and apply a print-like tone curve with exposure and contrast controls.
5. Deliver to the working space. Everything after this (colour balance, levels, curves…) is the normal pipeline.

**Controls:** film base colour; Auto button; exposure; contrast; per-channel shadow and highlight balance; temperature/tint.

**Nothing corrects itself continuously.** "Auto" is an action that sets numbers once; after that the numbers stay until the user changes them. This is what protects soup, redscale and cross-processing colour (decision #22d):

- Normal film: the first open of a raw negative runs Auto once.
- **Souped, Redscale or Cross-processed ticked (any of them):** Auto is **not** run. The photo opens with film-base removal and the roll's saved conversion if one has been applied, otherwise neutral defaults. The Auto button remains available but is the user's choice.

**Film stocks:** the app ships with **no** built-in film-stock database. A "film stock" is a saved conversion preset the user makes once from a good frame and reuses for the roll or the stock. **(call: this is how "film-stock adjustment" in decision #1 is interpreted. Manufacturer-accurate stock profiles would need calibration targets the user does not have.)**

**B&W:** the same on one channel: base, density, invert, tone curve.

**Film-border trimming:** a trim rectangle **set by hand** that excludes the rebate; it is the default crop of a raw scan. Auto never sets it: Auto finds the border only to read the film base and to keep the border and holder out of its statistics, and with a hand trim set it measures inside it. *(Amended 2026-11-28, Ste: Auto does colour only and he trims by hand, as he does in SilverFast instead of its automatic frame. His double exposures overlap frames and he extends 120 frames on purpose, so a scan often has border on its long edges only and picture running off its ends, and where the picture ends is his choice. Long scans, up to a strip of three 6 × 6 frames or six 35 mm frames, are in scope.)*

**Benchmark:** one frame scanned both ways (8-bit SilverFast positive and 64 Bit HDRi RAW; sample still to be supplied). A cross-processed scan is also to be supplied, to check that Auto stays off and the conversion keeps its colour. The conversion must get visibly close to the SilverFast positive from Auto alone and match or beat it after hand adjustment, in the user's judgement. Once this passes, the user switches all new scanning to RAW.

**Raw slides** need no conversion and are usable from stage 1.

## 8. Tone and colour tools (stage 2)

- **Histogram:** of the final image inside the crop, RGB overlaid plus luminance, computed from the fit-view pyramid level; optional clipping warning overlay. **(call on the clipping overlay.)**
- **Levels is the user's most-used tool (corrected by the user 2026-11-11).** It is built first in stage 2, sits directly under the histogram, opens expanded, and gets the most attention to feel and responsiveness.
- **Levels:** input black, gamma, white; output black, white; for master and each of R, G, B; black, white and grey eyedroppers that sample a small averaged area.
- **Curves ("full-featured" means all of the following; list confirmed by the user 2026-11-11):**
  master and per-channel R/G/B curves; unlimited points; drag, add by click, delete by dragging off or Delete key; arrow-key nudge; numeric input/output fields for the selected point; click-and-drag **on the image** to place and move a point for the tone under the cursor; the histogram drawn behind the curve; a live marker showing where the pixel under the cursor sits; smooth interpolation that behaves like Photoshop's; black/white/grey eyedroppers; per-channel and whole-tool reset; save and load curve presets.
- **Colour balance:** temperature and tint.
- **Saturation and Vibrance:** vibrance boosts muted colours more than saturated ones and protects skin tones.
- **B&W conversion:** R/G/B mix sliders with a few filter-style presets (neutral, red, orange, yellow, green). **(call)**
- **Toning:** a tone colour and strength, with presets (sepia, selenium, cyanotype blue) and an optional split between shadows and highlights. **(call)**
- Every panel has an on/off toggle (for before/after of that one tool) and a reset.

## 9. Healing

### 9.1 Manual tools (stage 4)

| Tool | Behaviour |
|---|---|
| **Clone stamp** | Plain copy from an Alt-clicked source, aligned offset, soft-edged brush. |
| **Healing brush** | User-picked source. Texture comes from the source; tone and colour are matched to the destination's surroundings by gradient-domain (Poisson) blending. |
| **Spot healing** | Click or paint; the app chooses the source by searching nearby for the best match to the area around the defect, avoiding other known defects. |
| **Content-aware fill** | For larger areas: patch-based synthesis (PatchMatch family), multi-scale. Never generative. |

Brush: size, hardness, `[` `]` to resize; mouse only.

### 9.2 Grain matching

Every heal is done in two layers **(call on the method; the requirement is that grain matches)**:

- **Structure** (the image without its grain) is repaired by the blending methods above.
- **Grain** (the fine residual) is never blended or averaged, because averaging is exactly what makes repairs look smooth. It is re-synthesised by sampling real grain from the surrounding area at matching tone, per channel.

The result is then checked against the surrounding grain statistics (strength by fineness band, per channel); the harness scores this same measure.

### 9.3 Automatic dust (stage 5)

**Flow:** the user presses "Find dust". Candidates appear as an overlay, each already repaired with spot healing (strands and scratches with the hair and scratch repairs). Each is a normal heal item that can be toggled or deleted individually, at any time. A sensitivity slider re-runs detection. Nothing is applied without being visible in the overlay, and the user reviews at 100%.

**From the image alone (always available, the only option for silver B&W and Kodachrome):**
- Polarity from Film setup: bright defects for negative film, dark for slide film.
- A candidate is small, sharp-edged, and stands out from its surroundings by more than a multiple of the **local grain level**, so the same sensitivity works on fine and coarse film. Broad uneven density (the mottling in the 120 B&W samples) is ignored by construction because only small-scale structure is examined.
- Hairs and fibres: thin curved line detection, linked into strands.

**From the IR page (when present):**
- Defects are dark in IR. The threshold is relative to the local IR base, not fixed; the faint image bleed-through and scanner line noise seen in the test file are removed first.
- IR is used for **finding only**. The app's own healing does the repair.
- IR and image-based results are merged; with IR present, IR is trusted first.

**Souped film mode (Film setup → Souped = yes):**

| Case | Behaviour |
|---|---|
| Souped colour negative, with IR | IR is the primary detector. Image-based detection only adds bright, sharp marks. |
| Souped negative (colour or B&W), no IR | Only **bright, sharp-edged** marks are candidates, at a stricter threshold. Dark or soft marks are never candidates. |
| Souped slide, with IR | IR only. |
| Souped slide, no IR | Automatic detection is **off**; manual tools only. The app says why. |

Known limit, to be verified when a souped HDRi RAW sample exists: lifted or flaking emulsion and dried surface residue may show in IR and be offered as dust. Review catches these, and the **"don't touch" brush** lets the user paint areas that detection must ignore; these exclusion areas are saved with the photo.

**Other stage 5 tools:**
- **Hair tool:** drag roughly along a hair; the app snaps to the actual strand and heals along it.
- **Scratch tool:** click the two ends (or drag along) a long straight scratch; the repair runs across the scratch direction. Handles the sharpening halos seen beside scratches in existing scans by widening the repaired band.

### 9.4 Newton rings (stage 6)

The user paints over the affected area and sets a strength. The tool reduces the banding in the band of spatial sizes the rings occupy (spacing about 20–40 px in the samples) while leaving grain (finer) and real tonal gradients (broader) alone. On colour film the rainbow colour component is the strongest handle and is removed more aggressively than brightness; on B&W only the brightness banding can be reduced, so the result is weaker.

This is a **reduction, not a removal** (accepted in decision #13). It is the least certain part of the design, so stage 6 starts with a short throwaway experiment on `OK_WITH_NEWTON.tif` and `BAD_WITH_NEWTON.tif` before its plan is fixed. Placement in scan space after heals is a **(call)** that the experiment may overturn.

## 10. Geometry, sharpening, resize (stage 7)

- **Crop:** free or fixed ratio (original, 1:1, 3:2, 4:3, 5:4, 16:9, custom), with a rule-of-thirds overlay. **Rotate** 90° either way. **Flip** horizontal and vertical. **Straighten:** a slider and a draw-a-line tool. All non-destructive.
- **Sharpen:** unsharp mask (amount, radius, threshold) on brightness only, applied last, after resize. The panel shows a note when the view is not at 100%.
- **Resize:** part of export and print (section 6.4), not a change to the document.

Until stage 7 exists there is no free cropping: 90° rotation is available from stage 1 so that scans can be turned the right way up, and the film-border trim rectangle from stage 3 (section 7, set by hand) already crops raw scans to the frame. **(call)**

## 11. The app

### 11.1 Layout (decided as the starting point; look refined in stage 10)

- **Centre:** the image. Zoom to fit, 100%, and arbitrary zoom about the cursor; pan by Space-drag; before/after by holding a key and as a split view.
- **Right:** histogram, then collapsible panels: Levels first (most used), then Film setup, Negative conversion (raw negatives only), Colour balance, Curves, Saturation, B&W and toning, Sharpen.
- **Bottom:** the tool bar (hand, zoom, crop, clone, heal, spot, fill, hair, scratch, Newton, exclusion brush, eyedroppers) and the **thumbnail strip**.
- **Top:** file name, version switcher, notices (assumed profile, souped mode), Export and Print.

### 11.2 Thumbnail strip

Shows the TIFFs in the open photo's folder, in filename order, with next/previous (arrow keys). A thumbnail shows the **edited** look when a sidecar exists (from its stored preview), otherwise the scan's own embedded preview or a quick decode. Thumbnails are generated in the background and cached in the app's cache folder. Switching photo saves the current one first.

### 11.3 Shortcuts

Photoshop's, where a matching function exists (Cmd on Mac, Ctrl on Windows): undo/redo, fit (0), 100% (1), zoom in/out, Space to pan, `[` `]` brush size, J heal, S clone, C crop, L levels, M curves, Alt-click to set a source, E export, P print. The full table is fixed in the stage plans.

### 11.4 Behaviour rules

- Scales cleanly between the 1080p laptop and the Retina Mac.
- Nothing blocks: long operations show progress and can be cancelled.
- Errors are plain sentences saying what happened and what to do; a bad file never takes the app down.

## 12. Testing and the quality bar

### 12.1 Layers of testing

1. **Unit tests** for every operation, the TIFF matrix (generated fixtures covering every row of 6.1), sidecar round-trips and migrations, colour transforms against lcms2 reference values.
2. **Golden renders:** fixed edit documents rendered headlessly and compared with stored results within a tight tolerance, to catch accidental changes to output. Mac and Windows must agree with each other within that tolerance.
3. **Sample checks:** every file in `samples/` opens, classifies correctly, round-trips through export, and stays inside the memory budget. `samples/` is not in the repository, so these run locally on a machine that has it and are skipped in CI. CI uses generated fixtures only; none of the user's photographs are committed. **(call)**
4. **CI:** GitHub Actions on the existing repository, building and testing on macOS and Windows for every push.
5. **Performance checks** on the Windows laptop at the end of every stage (section 13).
6. **The user's eye**, on both machines, at the end of every stage.

### 12.2 Healing quality harness (from stage 4)

A command-line tool that scores healing without anyone looking:

- **Clean regions** are rectangles listed in a manifest, chosen once from **untouched** scans only (never from files marked edited or Photoshop-saved).
- **Synthetic damage** is stamped onto them: dust specks, hairs, scratches, in both polarities, blurred to match scanner sharpness. Defect shapes are also lifted from the **real IR page** of the HDRi test scan, so the fake dust has real dust's shapes. **(call)**
- The damaged region is healed (by each manual method with a scripted stroke, and by auto-detect + heal) and compared with the untouched original.

Scores, recorded per commit in a history file kept in the repository:

| Score | What it catches |
|---|---|
| Error against the original inside the heal | wrong content |
| Grain match (strength per fineness band, per channel, inside vs around) | smooth or over-gritty repairs |
| Seam score (tone step at the heal's edge) | visible outlines |
| The same three under a strong contrast curve | heals that only hide under gentle tone |
| Detection: found / missed / false alarms | auto-dust accuracy |
| False alarms per megapixel on `120-bw` (mottle) and the souped samples in souped mode | "must not touch" behaviour; target is effectively zero on soup marks |

A drop beyond a set margin in any score fails the build's quality gate. Thresholds are set from the first working version and only ever tightened.

The harness guards against going backwards. **The user's eye at 100% remains the final judge** of whether a stage is good enough.

## 13. Performance and memory targets **(call; all measured on the Windows laptop)**

| Measure | Target |
|---|---|
| Open a 35mm 8-bit scan to first sharp view | under 2 s |
| Open a 120 64 Bit HDRi RAW (about 300 MB) to first sharp view | under 6 s |
| Tone slider drag, fit view | at least 15 updates/s (30 on the Mac) |
| Pan and zoom | at least 30 frames/s |
| A dust-sized spot heal, click to result | under 0.3 s |
| Find dust on a 35mm frame | under 10 s, with progress |
| Export a 120 frame as 16-bit TIFF | under 30 s |
| Peak memory with a 120 HDRi RAW open | under 2.5 GB |

If a target cannot be met, it is reported at the stage review with the measured number rather than quietly relaxed.

## 14. Printing (stage 8) and cyanotype negatives (stage 9)

### 14.1 Printing

- **Flow:** Print opens the app's layout view (page preview; image size, position, fit/fill, ppi readout), with a button to the **standard OS print dialog** for printer, paper and driver settings. Any installed printer, any paper size the driver offers.
- **Colour modes:**
  1. **App manages colour:** convert to a chosen printer/paper ICC profile with a chosen rendering intent; the user turns off colour correction in the driver (the app reminds them).
  2. **Printer manages colour:** the app sends sRGB and the driver does the rest.
  3. **No colour adjustment:** pixel values go to the driver untouched.
- The image is resampled to the print size at the printer's resolution and sent as 8-bit with dithering. **(call: both operating systems' ordinary print paths are 8-bit.)**
- Implementation is native per OS behind one interface (Windows print dialog + GDI; macOS print panel + Core Graphics). There is no cross-platform Rust printing library to lean on, which makes this stage mostly platform code.

**"No colour adjustment" is a hard requirement on Windows**, because cyanoneg's calibration was made through the Windows Epson driver with its own "No Color Adjustment" setting. Acceptance test: print cyanoneg's step wedge from the app and from the current Photoshop route; cyanoneg's own analysis of the two scans must agree within its normal print-to-print variation.

On the Mac, the OS makes a true untouched path harder to guarantee. It is attempted, and labelled **unverified** in the UI until the same wedge test passes there. **(call)** Since cyanoneg itself runs only on Windows, this does not block the cyanotype workflow.

### 14.2 Cyanotype negatives

- **Stage 1 (A):** the "For cyanoneg" export preset (section 6.4).
- **Stage 9 (C):** the app reads a cyanoneg profile JSON (working space, blocker colour model, 256-entry curve, recorded driver settings) and produces the negative itself as an export or straight to print with "no colour adjustment". The order of steps is **whatever cyanoneg's `pipeline.py` does at the time stage 9 is built**; that code, not this document, is the authority. Acceptance: the app's output matches cyanoneg's output for the same input and profile **pixel for pixel** on a set of test images, checked automatically. The app shows the profile's recorded driver settings beside the Print button.
- Calibration (targets, chart reading, curve derivation, soft proof) stays in cyanoneg. Tricolour negatives are out of scope until cyanoneg's tricolour work is finished; then they are a follow-on. **(call)**

## 15. Build stages

Each stage gets its own implementation plan (written when the previous stage is accepted), ends with a working app on both machines, and is accepted by the user.

| # | Stage | Contents | Done when |
|---|---|---|---|
| 1 | **Foundation** | Workspace, CI on Mac + Windows. TIFF reader (full matrix, IR page kept). Colour management in, display, out. Tiled viewer with pyramid, zoom/pan. Film setup. Edit document, undo. Sidecar with versions. Thumbnail strip. 90° rotation. Export TIFF/JPEG with metadata and presets incl. "For cyanoneg". | Every sample opens correctly on both machines, including the 23,651 px strip and the HDRi RAW (shown as the raw negative it is); memory and speed targets met on the laptop; a cyanoneg-ready export goes through cyanoneg without Photoshop. |
| 2 | **Tone & colour** | Histogram, levels, curves, colour balance, saturation/vibrance, B&W conversion, toning, save/apply settings, before/after. | The user can take an 8-bit scan from open to exported final with tone and colour they are happy with, without Photoshop. |
| 3 | **Negative conversion** | Section 7, film-border trim. | Benchmark frame passes (section 7). **User switches to RAW scanning.** |
| 4 | **Healing I** | Clone, heal, spot heal, content-aware fill, grain matching, baked patches, quality harness. | The user cannot find their own heals at 100% on `BAD.tif`; harness baseline recorded. |
| 5 | **Healing II** | Auto-dust (image + IR), review overlay, souped mode, exclusion brush, hair tool, scratch tool. | Auto-dust clears most of `BAD.tif` and the HDRi frame with few false alarms; souped samples and `120-bw` mottle are left alone; harness detection scores recorded. |
| 6 | **Newton rings** | Experiment first, then the tool. | Rings in both Newton samples visibly reduced with no damage to grain or sky gradients. |
| 7 | **Geometry & output finishing** | Crop, straighten, flip, sharpen, resize refinements. | Photoshop no longer needed for any photo edit. |
| 8 | **Printing** | Section 14.1. | A colour-managed A4 photo print matches the Photoshop print; the wedge test passes on Windows. |
| 9 | **Cyanotype negatives** | Section 14.2 (C). | Pixel-for-pixel match with cyanoneg; a negative printed from the app makes a correct cyanotype. |
| 10 | **Polish** | Look and feel with the user, icons, installers. | Installed like a normal app on both machines; **subscription can be cancelled**. |

Installers are unsigned by default (the Mac will need a one-time right-click → Open; Windows will show a one-time SmartScreen prompt). Signing needs paid developer accounts and is the user's choice at stage 10. **(call)**

Deferred beyond stage 10: camera RAW/DNG, HSL, tricolour cyanotype negatives.

## 16. Risks

| Risk | Why it matters | Plan |
|---|---|---|
| Healing quality on coarse grain | The top priority, and the hardest to get truly invisible | Two-layer healing; harness from the first day of stage 4; user review at 100% |
| Memory and speed on the 8 GB laptop | The anti-goal | Tiled design from stage 1; measured every stage |
| Printing with no colour adjustment | cyanoneg's calibration depends on it | Wedge test as the acceptance gate; Windows first; Mac labelled until proven |
| Display colour on the Mac drawing surface | Double colour management would make everything subtly wrong | Checked in stage 1 against a reference image in Preview/Photoshop |
| Newton rings | No established reliable method | Experiment before planning; "reduction" already accepted |
| Negative conversion matching the look the user is used to | Decides whether the switch to RAW scanning happens | Benchmark frame; presets per roll; full manual control |
| IR on souped film with lifted emulsion | May flag intended texture | Review overlay, exclusion brush; verify with a souped HDRi sample |
| UI toolkit limits for the curves editor and brush overlays | These are custom-drawn widgets | Built early in stage 2 and 4; they are ordinary custom painting in egui |

## 17. Calls made in this design (all confirmed by the user 2026-11-11)

These are the choices not explicitly decided in the requirements sessions. Each is marked **(call)** where it appears above.

1. **Healing works on the scan itself, before conversion and tone** (4.2). Heals survive any later change; one set of dust work serves every look.
2. **Heals are saved as both instructions and finished pixels** (5.2), so an approved repair never changes.
3. **One sidecar file per scan**, `name.tif.pedit`, next to the scan (5.1); autosaved; no Save button.
4. **A new version starts as a copy**, heals included (5.3).
5. **Undo history is per session** (4.5); the edits themselves are always re-editable.
6. **Presets never include heals, crop or Newton areas** (5.4), and live in a Documents folder.
7. **No built-in film-stock database**; a stock is a conversion preset the user saves (7).
8. **Souped, redscaled and cross-processed photos never run automatic colour balance on open** (6.2, 7).
9. **Raw slides are assumed to be linear Adobe RGB** unless told otherwise (6.3); raw scans export as Adobe RGB / Gray Gamma 2.2 by default.
10. **What "full-featured curves" contains** (8), plus the B&W mix and toning controls.
11. **No layers, masks, selections or local tone adjustments** (2).
12. **Grain is repaired separately from structure** (9.2).
13. **Free cropping arrives in stage 7**; before that there is 90° rotation (stage 1) and border trimming on raw scans (stage 3) (10).
14. **Printing sends 8-bit**; the Mac's untouched-colour path is labelled unverified until the wedge test passes (14.1).
15. **Tricolour cyanotype negatives are out of scope** for stage 9 (14.2).
16. **Performance targets** in section 13.
17. **Unsigned installers** unless the user wants to pay for signing (15).
18. **None of the user's photographs are committed** to the repository; tests in CI use generated images (12.1).
19. Technical choices with no user-visible effect: CPU pixel pipeline, linear ProPhoto working space with perceptual tool encoding, lcms2, the `tiff` crate, 512 px tiles, crate layout, permissive licences only.

## 18. Left to the builder

Free to decide in the stage plans, within everything above: exact crate versions and layout; tile and cache sizes; solver choice for Poisson blending; PatchMatch variant; detector internals and thresholds (the harness is the referee); sidecar JSON field names; panel styling before stage 10; the full shortcut table; thumbnail cache format.

## 19. What happens next

1. The user reviews this design (the plain-English version is the one to read) and the calls in section 17.
2. On approval, the stage 1 implementation plan is written.
3. Building starts with stage 1.
