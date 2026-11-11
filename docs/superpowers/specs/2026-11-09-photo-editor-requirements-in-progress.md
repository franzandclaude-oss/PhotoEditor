# PhotoEditor: Requirements (design session in progress)

**Status:** Brainstorming, 14 questions answered; technology chosen. Not yet an approved design. No code written.
**Date:** 2026-11-09
**Plain-English version:** `2026-11-09-photo-editor-requirements-in-progress-PLAIN.md`

## Goal
Standalone desktop photo editor for **Mac and Windows** that fully replaces the user's
Photoshop subscription for editing film scans. Healing quality is the top priority.

## Decisions so far

| # | Topic | Decision |
|---|-------|----------|
| 1 | Input state | Scans arrive as **positives** (already inverted). Future: negative→positive conversion, so the architecture must allow it without rework. |
| 2 | Film type | **Colour and B&W.** |
| 3 | Formats | **35mm and medium format** (120/620/127). |
| 4 | Capture | **Epson V600** flatbed for now, scanned with **SilverFast 9.2** (not Epson Scan; confirmed from existing scans 2026-11-09, see *Sample scan findings*). **Future: camera scanning**, so the input layer must not be TIFF-only (camera RAW/DNG later), and that pairs with the future negative-inversion work. |
| 5 | Healing workflow | **Both** auto dust detection (with review overlay and per-fix undo) **and** a manual healing brush, chosen per photo. |
| 6 | Infrared (ICE) | V600 has Digital ICE, but Epson Scan does not export the IR channel. **Primary dust detection must work from image data alone** (required for B&W anyway). Optional future: read the IR channel from VueScan/SilverFast 64-bit RGBI TIFFs. **Update 2026-11-09:** the user already scans with SilverFast, so IR is reachable by changing scan settings (64-bit HDRi/RGBI output) rather than changing software; existing scans are 8-bit RGB with no IR. Whether to make IR a first-class input is **to decide**. |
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
| 19 | Build order | 1 Foundation (16-bit TIFF I/O, viewer, undo, sidecar, export, colour management, Mac+Win CI) → 2 Tone & colour (histogram, levels, curves, sat/vibrance) → 3 Healing I (healing + spot brush, grain matching, quality harness) → 4 Healing II (auto-dust + review overlay, hair tool, scratch tool) → 5 Newton rings → 6 Crop/rotate/straighten, sharpen, resize → 7 Polish (look, installers). Deferred: negative inversion, camera RAW, IR channel, HSL. |
| 20 | Input formats | **TIFF only** for opening (plus camera RAW/DNG when camera scanning arrives). **No JPEG input**: the user always scans/shoots to TIFF. JPEG remains an **export** format only (#11). Decided 2026-11-11. |
| 14 | Hardware | **Mac:** MacBook Pro, Apple M1 Pro (10-core CPU, 16-core GPU), 32 GB RAM, Retina 3456×2234, macOS 26.5. **Windows PC:** ASUS VivoBook Flip 14 (TP420UA, 2-in-1 touchscreen laptop), AMD Ryzen 5 5500U (6 cores / 12 threads), **8 GB RAM** (2×4 GB DDR4-3200, ~7.4 GB usable), **integrated** AMD Radeon graphics (512 MB reserved, shares system RAM), 1920×1080 display, 256 GB NVMe SSD (~93 GB free), Windows 11 Home 64-bit build 26300. Recorded 2026-11-09. |

## Implied technical requirements
- Full **16-bit pipeline** end to end (no silent 8-bit conversion); high-precision float processing internally. Must also open **8-bit** TIFFs (all current scans are 8-bit) and work on them at full precision internally.
- TIFF input must handle **uncompressed and LZW** (both present in current scans) and embedded **Adobe RGB (1998)** profiles (all current scans); convert correctly to sRGB for JPEG export.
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

## Still to decide
1. Whether to make the SilverFast IR channel (64-bit RGBI) a first-class input (see decision #6).
2. Testing approach, including sample scans from the user (clean, dusty, scratched, Newton rings; colour and B&W).

## Sample collection (2026-11-11)
- `samples/` created with `35mm-colour/`, `35mm-bw/`, `120-colour/`, `120-bw/` (`120` = any medium format). User is sourcing test scans from an external drive.
- **Untouched SilverFast TIFFs** (dusty, hairs, scratches, Newton rings) are the primary test material. The quality harness takes clean regions from these, so separate untouched "clean" scans are not required.
- The user's clean scans are all Photoshop-edited. They are welcome but must have **`edited` in the filename**: use them for tone/colour reference and as a Photoshop-written-TIFF compatibility test, **never for grain statistics**.
- The user's B&W scans may exist only as JPEG. JPEGs are visual/damage reference only (compression destroys grain). At least 2–3 untouched B&W SilverFast TIFFs are needed for healing tests; re-scan if none exist.

## Next step (session ended 2026-11-09)
On the Windows PC:
1. ~~Record the PC specs (CPU, RAM, GPU dedicated/integrated, Windows version) in decision #14.~~ Done 2026-11-09.
2. Gather 6–10 unedited Epson Scan TIFFs: clean colour, dusty colour, B&W with dust/hairs, scratched, Newton rings (if any), at least one 35mm and one medium format.
   Sample scans are **not** committed (`samples/` is gitignored); get them onto the Mac in `samples/` (e.g. USB/cloud drive).
3. Back on the Mac: inspect the samples (bit depth, dimensions, ICC profile, compression), then write the final design spec for approval, then the implementation plan.
