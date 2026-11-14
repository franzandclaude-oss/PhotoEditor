# Stage 1: measured results

Numbers the stage 1 plan (`2026-11-11-stage-1-foundation.md`) asks to be measured rather than assumed. Each section names the task and step it belongs to.

## Task 5, step 5: near-black round trip through the working space *(M3)*

### In plain English

When a photo's numbers are converted into the app's internal colour space and straight back again, they should come back unchanged. For three of the four profiles tested (sRGB, ProPhoto, Gray Gamma 2.2) they do, exactly, for every possible value. For Adobe RGB, a colour channel that is almost pure black can come back very slightly different (at most 19 parts in 65,535) when the other channels of the same pixel are bright. That is far too small to see. Everything that is not almost black comes back within one part in 65,535.

The Mac and the Windows laptop give exactly the same figures.

### What was measured

The ignored test `measure_near_black_roundtrip` in `crates/pe-color/tests/color.rs`:

```
cargo test -p pe-color -- --ignored --nocapture measure_near_black_roundtrip
```

It sends **every 16-bit value 0..=65535** in one channel through `ToWorking` → `FromWorking` (same profile) → `quantize_u16`, using the committed built-in profiles and the real transform settings (relative colorimetric, black-point compensation, float working side). For RGB profiles each of R, G and B is swept in turn with the other two channels held at 0, then 32768, then 65535.

Columns:

- **max error**: the largest difference, in 16-bit steps, between input and output in the swept channel, anywhere in the range, and the input value where it happened.
- **threshold**: the highest input value at which the swept channel's error is more than 1 step ("none" = never more than 1 step).
- **held channels**: the largest error in the two channels that were held still, and the swept value where it happened.

### macOS

Apple M1 Pro (aarch64), macOS 26.5.1, rustc 1.99.1, lcms2 6.2.0 / lcms2-sys 4.0.7 (bundled Little CMS 2.19, static), measured 2026-11-12. Debug and release builds give identical figures.

| Profile | Others at | Swept | Max error (steps) | At input | Threshold | Max error in held channels | At swept input |
|---|---|---|---|---|---|---|---|
| Adobe RGB | 0 | R | 0 | - | none | 19 | 64527 |
| Adobe RGB | 0 | G | 0 | - | none | 15 | 52044 |
| Adobe RGB | 0 | B | 0 | - | none | 19 | 61231 |
| Adobe RGB | 32768 | R | 6 | 6 | 19 | 0 | - |
| Adobe RGB | 32768 | G | 7 | 0 | 14 | 0 | - |
| Adobe RGB | 32768 | B | 4 | 0 | 9 | 0 | - |
| Adobe RGB | 65535 | R | 15 | 0 | 120 | 0 | - |
| Adobe RGB | 65535 | G | 14 | 2 | 63 | 0 | - |
| Adobe RGB | 65535 | B | 12 | 0 | 29 | 0 | - |
| sRGB | 0, 32768, 65535 | R, G, B | 0 | - | none | 0 | - |
| ProPhoto | 0, 32768, 65535 | R, G, B | 0 | - | none | 0 | - |
| Gray Gamma 2.2 | (single channel) | grey | 0 | - | none | - | - |

(The sRGB and ProPhoto rows stand for nine measurements each, all zero.)

Reading the Adobe RGB rows:

- With the other channels at 0, the swept channel is always exact, but the two held channels, which are themselves at 0 and so are the near-black ones, come back as much as 19 steps above 0 when the swept channel is bright. This is the same effect seen from the other side, and it is the largest error found.
- With the other channels at 32768 or 65535, only a swept channel at or below 120 is ever more than 1 step off, and by at most 15 steps. The held (bright) channels are always exact.
- In every case the error is confined to a channel whose own value is at or below 120. No channel above that is ever more than 1 step off.

Worst case on macOS: **threshold 120, largest error 19 steps.** Both are inside the plan's stop limits (threshold ≤ 1023, error ≤ 64 steps).

### Windows

AMD Ryzen 5 5500U (x86_64, 7.4 GB), Windows 11 Home, rustc 1.99.1, the same lcms2 versions, measured 2026-11-12 (debug build).

**Every one of the 28 rows is identical to the macOS table above**, figure for figure: the same errors at the same input values. Worst case on Windows: **threshold 120, largest error 19 steps**, the same as the Mac.

### Constants committed

`crates/pe-color/src/precision.rs`, each the measured figure rounded up to the next power of two:

- `NEAR_BLACK_THRESHOLD_U16 = 128` (measured 120 on both computers)
- `NEAR_BLACK_MAX_ERROR_U16 = 32` (measured 19 on both computers)

The plan asks for the larger of the two platforms' figures. Both give the same figures, so the constants stand and are no longer provisional.

## Task 6b: real-sample smoke test and load times

### In plain English

Every one of the 21 sample scans opens and loads in full, each is the kind of file the plan expected (with one correction to the plan's table, below), and none of them is altered by being opened: each file was checked byte for byte before and after.

On the Mac, loading is fast. The slowest sample (the compressed 120 colour scan `BAD.tif`) takes about 0.7 seconds; the uncompressed ones, including the HDRi RAW and the very wide strip, take a few hundredths of a second. The memory used is almost exactly the size of the picture's own buffers: nothing large is held on the side.

The Mac is much faster than the Windows laptop the targets are set for. The targets (35mm 8-bit under 2 s, 120 HDRi RAW under 6 s) are judged on the laptop: its figures are in the Windows section below, and every sample is inside its target there too.

### What was run

```
cargo test -p pe-engine --test samples -- --nocapture
cargo run --release -p pe-engine --example open_bench -- <file>
```

`samples.rs` hashes every TIFF under `samples/` (blake3, whole file), then for each: `peek_meta`, the header, the page roles, and a full `load_scan` with `Linearizer::identity()`; checks channels, depth, size and pages against the table in Task 17 step 1; checks that the memory ledger holds exactly `scan_bytes_needed` while the scan is alive and nothing once it is dropped; then hashes every file again. Result: **21 of 21 pass; all 21 files unchanged.** No reader fix was needed, so no fixture was added to Task 4's matrix.

`open_bench` times the open sequence (open, stamp, header, fingerprint, load of every row, all reduced levels built) in a process of its own and prints the process's peak resident memory. Reduced levels are averaged through the embedded profile where there is one, as the app will do.

### macOS

Apple M1 Pro (aarch64, 32 GB), macOS 26.5.1, rustc 1.99.1, release build, measured 2026-11-12. Five runs each, file already in the system's cache (so this is decode and pyramid time, not disk time); the median is given. Ledger budget 2 GiB, as on the 8 GB laptop.

| Sample | Image | Stored as | Load (s) | Ledger (MB) | Peak resident (MB) |
|---|---|---|---|---|---|
| `35mm-colour/Lots.tif` | 2285×1517 RGB 8-bit | uncompressed | 0.026 | 13.8 | 17.9 |
| `120-colour/BAD.tif` | 5373×6793 RGB 8-bit | LZW, predictor | 0.689 | 145.9 | 151.0 |
| `35mm-colour/64_Bit_HDRi_RAW.tif` | 4569×3018 RGB 16-bit + IR | uncompressed | 0.034 | 137.8 | 140.9 |
| `souped-bw/22 - … Nico_2.tif` (the 23,651 px strip) | 23651×3021 grey 8-bit | uncompressed | 0.030 | 95.3 | 97.8 |
| `35mm-colour/Edited.tif` | 3000×2186 RGB 16-bit | LZW | 0.229 | 52.3 | 56.7 |
| `120-colour/OK_WITH_NEWTON.tif` | 5445×6793 RGB 8-bit | uncompressed | 0.069 | 147.8 | 152.6 |
| `35mm-bw/OK.tif` | 4550×2980 grey 8-bit | uncompressed | 0.010 | 18.1 | 20.6 |
| `120-bw/… HP5_8.tif` | 2685×3430 grey 8-bit | LZW, predictor | 0.077 | 12.2 | 14.8 |

By class of sample (all 21 files, single runs): 35mm 8-bit, colour or black and white, 0.01 to 0.12 s and 14 to 21 MB; 35mm 16-bit, 0.03 to 0.26 s and 57 to 141 MB; 120 black and white, 0.02 to 0.10 s and about 15 MB; 120 colour, 0.07 to 0.92 s and about 150 MB; souped colour, 0.05 to 0.35 s and about 60 MB; the wide strip, 0.03 to 0.17 s and 98 MB.

"Ledger" is what the memory ledger counted: level 0, the reduced levels and the infrared page. Peak resident memory is 2.5 to 5 MB above it in every case, so the ledger is an honest account of what a loaded scan costs.

### The 16-bit LZW file (`Edited.tif`)

The plan asks whether LZW decoding is slow enough to threaten the 6 s target at 120 size. On the Mac its 39 MB of pixels (level 0) are decoded, and the levels built, in 0.23 s. A 120 frame at 16 bits is about 220 MB, 5.6 times as much, so about 1.3 s on this machine at the same rate. That leaves room for a laptop four times slower, so strips are **not** decoded in parallel. This is to be confirmed on the laptop: if this same file takes more than about 1 s there (6 s × 39 / 220), the question is open again.

### Where the plan's table and the real files differ

- **`souped-bw/22 - …_2.tif` has two pages, not one.** The table in Task 17 step 1 lists no second page for the wide strip. The file has a 3427×437 reduced image after the main one, marked as a reduced image by SilverFast; the reader classes it as a thumbnail, which is right. `samples.rs` expects it. The table in the plan should say so.
- Everything else in the table matches. Of the six souped colour scans, three have a thumbnail page and three do not.

### The plan's memory figures, checked

Task 6 says the largest expected scan (120 HDRi RAW) uses about 220 MB for level 0, 73 MB for the reduced levels and 73 MB for the infrared page, about 367 MB in all. Worked out with `scan_bytes_needed` for 5400×6800: 220.3 MB + 73.1 MB + 73.4 MB = 366.9 MB. The figures stand. (There is no 120 HDRi RAW sample yet; Task 17 step 3 synthesises one.)

### Windows

AMD Ryzen 5 5500U (x86_64, 7.4 GB), Windows 11 Home, rustc 1.99.1, release build, measured 2026-11-12. Five runs each, file already in the system's cache; the median is given. Ledger budget 2 GiB. Peak memory is the process's peak working set.

**In plain English:** on the laptop every sample opens well inside its target. An ordinary 35mm scan loads in about a tenth of a second or less, and the HDRi RAW in a tenth of a second (targets: 2 s and 6 s). The slowest file is the compressed 120 colour scan `BAD.tif` at 2.0 s. The laptop is about three times slower than the Mac on compressed files, and memory use is the same as on the Mac.

`samples.rs`: **21 of 21 pass; all 21 files unchanged**, as on the Mac.

| Sample | Image | Stored as | Load (s) | Ledger (MB) | Peak working set (MB) |
|---|---|---|---|---|---|
| `35mm-colour/Lots.tif` | 2285×1517 RGB 8-bit | uncompressed | 0.068 | 13.8 | 19.2 |
| `120-colour/BAD.tif` | 5373×6793 RGB 8-bit | LZW, predictor | 2.007 | 145.9 | 151.6 |
| `35mm-colour/64_Bit_HDRi_RAW.tif` | 4569×3018 RGB 16-bit + IR | uncompressed | 0.101 | 137.8 | 142.9 |
| `souped-bw/22 - … Nico_2.tif` (the 23,651 px strip) | 23651×3021 grey 8-bit | uncompressed | 0.109 | 95.3 | 100.1 |
| `35mm-colour/Edited.tif` | 3000×2186 RGB 16-bit | LZW | 0.719 | 52.3 | 57.8 |
| `120-colour/OK_WITH_NEWTON.tif` | 5445×6793 RGB 8-bit | uncompressed | 0.213 | 147.8 | 153.3 |
| `35mm-bw/OK.tif` | 4550×2980 grey 8-bit | uncompressed | 0.026 | 18.1 | 22.9 |
| `120-bw/… HP5_8.tif` | 2685×3430 grey 8-bit | LZW, predictor | 0.211 | 12.2 | 17.1 |

By class of sample (all 21 files, median of five runs): 35mm 8-bit, colour or black and white, 0.03 to 0.23 s and 19 to 23 MB; 35mm 16-bit, 0.10 to 0.72 s and 58 to 143 MB; 120 black and white, 0.02 to 0.21 s and about 17 MB; 120 colour, 0.21 to 2.0 s and about 150 MB; souped colour, 0.11 to 0.75 s and about 61 MB; the wide strip, 0.11 s and 100 MB.

Against the targets:

- **35mm 8-bit under 2 s:** met with room to spare (slowest 0.23 s, the compressed `Few.tif`).
- **120 HDRi RAW under 6 s:** no such sample exists yet (Task 17 step 3 synthesises one). The 35mm HDRi RAW loads in 0.10 s; SilverFast writes these uncompressed, so a 120 one, 2.7 times the size, should take well under a second.
- **The 16-bit LZW question (above):** `Edited.tif` takes 0.72 s on the laptop, under the 1 s line set above. At that rate a 16-bit LZW 120 frame would take about 4 s, inside the 6 s target, so strips are still **not** decoded in parallel. The question is closed unless a real file shows otherwise.
- **Worth knowing, no target set:** an 8-bit LZW 120 colour scan (`BAD.tif`) takes 2.0 s. The 2 s target is for 35mm, so nothing is missed, but compressed 120 scans are the slowest thing to open on the laptop.

Peak memory is 5 to 6 MB above the ledger in every case, so the ledger is an honest account on Windows too.

## Task 10: a JPEG's details as Windows shows them

### In plain English

A JPEG written by the app, with a copyright of `© 2026 Renée Test` and a camera of `Minolta Café X-700`, shows both correctly in Windows: the `©` and the accented letters are right. The film shows too, as a tag and in the title.

### What was checked

Windows 11 Home, 2026-11-12. A 64×48 JPEG was written with `pe_io::write_jpeg` and its details read back through the Windows shell, which is where Explorer's Properties, Details page gets them:

| Windows property | Shown |
|---|---|
| Copyright (`System.Copyright`) | `© 2026 Renée Test` |
| Camera model (`System.Photo.CameraModel`) | `Minolta Café X-700` |
| Tags (`System.Keywords`) | `Ilford HP5` |
| Title (`System.Title`) | `Film: Ilford HP5` |

The file carries each of these twice, in the Exif block and in the XMP block, and Windows does not say which copy it read. What is confirmed is that the result on screen is right.

## Task 1b: colour pass-through *(spike)*

### In plain English

The viewer will put exact colour numbers on screen and trusts the computer not to change them on the way. This is now checked on both machines: on the Mac and on the Windows laptop, every test patch reached the screen with exactly the number put in, with no extra settings needed.

### macOS

MacBook Pro (Apple M1 Pro), built-in display, 2026-11-13. The spike (`spikes/colour-passthrough`, not in git) showed its patches one texel per physical pixel (`pixels_per_point` 2). wgpu chose the surface format `Bgra8Unorm` (not an sRGB one) on Metal. The patch area was captured with `screencapture`, which saves the display's own values (tagged Display P3, the display's profile; this is the same reading as Digital Color Meter's "Display native values"), and every pixel was read back by a script:

| Patches | Put in | Read back |
|---|---|---|
| 17 neutral steps | 0, 16, 32 … 240, 255 | identical, every pixel |
| R, G, B | 64, 128, 255 each | identical, every pixel |
| 0–255 ramp | 512 pixels | 0 differ |

Configuration needed: none. The plan's tolerance was ±1; the result is exact.

### Windows

Laptop (AMD Ryzen 5 5500U, AMD Radeon integrated graphics, driver 20.40.36), built-in 1920×1080 display at 150 % scaling, Windows 11 Home, 2026-11-13. wgpu used the Vulkan backend and chose the surface format `Bgra8Unorm` (not an sRGB one), the same as on the Mac. The spike showed its patches one texel per physical pixel (`pixels_per_point` 1.5; the image starts 8 points = 12 physical pixels in from the window's corner).

The whole screen was captured with GDI (`Graphics.CopyFromScreen`) from a per-monitor DPI-aware process, so the capture is in physical pixels and holds the values the desktop sends to the display. A script found the patch block on screen by its first three grey steps against the purple background, then read every pixel back:

| Patches | Put in | Read back |
|---|---|---|
| 17 neutral steps | 0, 16, 32 … 240, 255 | identical, every pixel |
| R, G, B | 64, 128, 255 each | identical, every pixel |
| 0–255 ramp | 512 pixels wide | 0 differ |

62,080 pixels checked, 0 differ. Configuration needed: none. The result is exact, as on the Mac.

One thing to know when repeating it: the spike sizes its window for `pixels_per_point` 2, so at 150 % the window is too small and cuts off the last three grey steps and the bottom of the ramp. The first capture failed only for that reason (the cut-off pixels were the terminal behind). The window was enlarged and the check repeated.

## Task 16: export, checks on Windows

### In plain English

On the Windows laptop export works: each of the three ready-made settings makes the right file (size, bit depth, colour profile, print resolution), the exports look the same as the scan, the photo details go inside the file and Windows shows them, details are suggested from the file name, replacing a file asks first, and cancelling or closing during an export leaves nothing half-written.

### Windows

Same laptop as Task 13b, Windows 11 Home, 2026-11-14, commit `711c0b4`. All steps driven by Billy through the app (export window, clicks, typed names) with full-screen captures; files read back with a script and through Windows' own property system.

| Step (handover PLAIN, item 9) | Result |
|---|---|
| 1. `120-colour/BAD.tif`, each preset | Pass. Progress bar with *Cancel* while running, then "Exported to …" with *Show in folder*. Files: *TIFF 16-bit* 5373 x 6793, 16-bit LZW, Adobe RGB (the scan's own), 300 ppi, 13 s; *JPEG* 1620 x 2048, sRGB, 5 s; *For cyanoneg* 2242 x 2835, 16-bit uncompressed, sRGB, 360 ppi (200 mm), 6 s |
| *Show in folder* | Pass. Opened the folder with the file selected 2 times out of 3; the miss was the first try, with another Explorer window already open (Explorer's behaviour; the same `explorer /select` run from outside the app selects the file) |
| 2. The two TIFFs opened in the app | Pass. Against the original, on an 8 x 10 grid of the fitted view: TIFF 16-bit within 0.3 of 255 per cell, cyanoneg (sRGB) within 1.7 |
| 3. The JPEG's colours | Pass. Its sRGB values, read straight from the file (as any colour-correct viewer shows them on this sRGB screen), are within 2.2 of the app's view of the original per cell |
| 4. Details in the file | Pass. Windows' property system reads Camera "Mamiya 645", Copyright "© Ste Test 2026", Title "Film: Kodak Portra 400". A `souped-colour` scan with no details arrives with Film "Kodak 200", Camera "Minolta", Place "Whitefield - Bardedas", labelled "Suggested from the file name". Details entered once are remembered for that photo |
| 5. Same name again; cancel a TIFF | Pass. "Replace BAD.jpg? The file there now stays as it is until the new one is complete." (*Cancel* left it unchanged). A cancelled full-size TIFF leaves "Cancelled." with *Close*, and no file and no `.part` |
| 6. Close during an export | Pass. "An export is still running. Close and stop it?"; *Stop the export and close* closed the app within 3 s and left no file. If the question is left unanswered until the export finishes, the app closes on its own with the export complete (the close rule is re-checked continuously; nothing is lost) |

Seen along the way: with a long scan name (`S3 - 2 - Kodak 200 - Minolta - Whitefield - Bardedas_25.tif`) the top bar wraps onto three rows and *Export…* moves to the third. The edits files, exports, settings and thumbnail cache made by the check were deleted afterwards.

## Task 15: thumbnail strip, checks on Windows

### In plain English

On the Windows laptop the thumbnail strip works: it fills in with every scan in the folder in the right order, the arrow keys and clicks move between scans, a turned photo's small picture shows the turn, and the fit problem found in the last check is gone (a turned photo opened after one with a notice fits at once, centred, with a margin).

### Windows

Same laptop as Task 13b, Windows 11 Home, 2026-11-14, commit `d155009`. All steps driven by Billy through the app's own controls (Open dialog, clicks, arrow keys) with full-screen captures.

| Step (handover PLAIN, item 8) | Result |
|---|---|
| 1. Open `souped-colour/…RR_5…` | Pass. All six scans in the strip, natural order (RR_5, RR_14, RR_29, then the others), filled within 1.5 s of opening; the photo fits with the new margin |
| 2. Right, right, right, left | Pass. RR_14, RR_29, Kepler, back to RR_29; the strip highlight and the file name follow each step |
| 3. Turn RR_29, step to the next | Pass. RR_29's small picture shows it turned; its edits file was written |
| 4. Click a small picture (Pokhara) | Pass. That scan opens and is highlighted |
| 5. `35mm-bw/OK.tif` (notice shown), then a turned `35mm-colour/Few.tif` with Open | Pass. Fits at once at 46%, centred with a margin, the same as straight after turning it (before decision 29 this came out at 29%, against the top) |

The edits files, settings and thumbnail cache made by the check were deleted afterwards.

## Task 14: editing controls, checks by hand on Windows

### In plain English

On the Windows laptop every editing control worked: turning saves itself and is still there after reopening, the shortcuts and undo work, versions can be made, switched, renamed and deleted, a folder's film setting carries over to its other new scans, colour profiles can be chosen (also from a file), and a damaged edits file brings up the right notice with *Start again*. Two small bugs and one change were found along the way and are noted for the Mac.

### Windows

Same laptop as Task 13b, Windows 11 Home, 2026-11-14, commit `d14530c`. Steps 1 to 3 checked by Ste at the screen; steps 4 to 6 driven by Billy through the app's own controls (Open dialog, clicks, typed paths) with full-screen captures.

| Step (handover PLAIN, item 7) | Result |
|---|---|
| 1. *Turn right* on `Few.tif`: turns, refits, `Few.tif.pedit` appears; reopened, still turned | Pass. A `.pedit.bak` also appeared after the second save, as designed |
| 2. Ctrl+[ / Ctrl+], Ctrl+Z / Ctrl+Shift+Z; *Undo* / *Redo* greyed when empty | Pass |
| 3. *New version…* "B&W", own turn, switching, *Rename…*, *Delete…* asks first | Pass |
| 4. Film *Slide* + *Souped* on `Few.tif`; a new scan from the same folder starts the same | **Pass when opened through the Open dialog** (`Edited.tif` started as Slide, souped; opening it wrote no edits file). First attempt failed: the folder memory is keyed by the path's exact spelling, and `Few.tif` had been launched with a forward-slash path (bug noted under Open items in the handover) |
| 5. `35mm-bw/OK.tif`: choosing *Greyscale, gamma 2.2* removes the no-profile notice, *Undo* brings it back; *From file…* on `Few.tif` with `sRGB Color Space Profile.icm` lists it as "sRGB IEC61966-2.1" | Pass; the choice was still selected on reopening |
| 6. `Few.tif.pedit` replaced with text, no backup: notice "The edits file is damaged and there is no backup." with *Start again* and no *Close*; *Start again* clears it | Pass. Fresh edits saved; the damaged file kept as `Few.tif.pedit.replaced`, not deleted |

Found along the way (all in the handover's Open items, for the Mac): Fit should leave a 5% margin (asked for by Ste); folder memory depends on the path's spelling; the automatic fit after switching from `OK.tif` to a turned `Few.tif` comes out at 29%, against the top of the viewer (*Fit* corrects it to 67%). Also seen twice: the fitted photo is a few physical pixels taller than the viewer (at 67% after a turn, and at 43% under the damaged-file banner), so its bottom edge is cut; the margin change covers it.

## Task 13c: screen colour profile and notices, checks on Windows

### In plain English

On the Windows laptop the notices are right, the app finds the screen's colour profile (sRGB), and a colour scan looks the same as in Photoshop: at 100% every pixel is within one step in 255 of Photoshop's, and nearly half are identical. Zoomed out the two apps differ slightly, because the app blends neighbouring pixels the way light mixes and Photoshop does not; that is intended.

### Windows

Same laptop as Task 13b (AMD Radeon integrated graphics, Vulkan, 1920×1080 at 150 %), Windows 11 Home, 2026-11-14, commit `77205db`, `cargo run -p pe-app`. Photoshop 2027 for the comparison.

| Check | Result |
|---|---|
| `35mm-bw/OK.tif` | Greyscale badge shown (checked by Ste) |
| `35mm-colour/64_Bit_HDRi_RAW.tif` | Raw-negative badge shown (checked by Ste) |
| Screen profile at start-up | `Screen colour profile: sRGB IEC61966-2.1` |
| `120-colour/EDITED.tif` against Photoshop, both at 100% | Every pixel within 1 step in every channel; 45.5% identical (278,880 pixels) |

How the comparison was made: both windows side by side, a GDI screen capture from a per-monitor DPI-aware process (physical pixels, the values sent to the display), the two 100% views aligned by searching for the offset that best matched a 160 × 160 patch, then every overlapping pixel compared. Means: app R 42.50, G 56.50, B 49.21; Photoshop R 42.42, G 56.41, B 49.14. The one-step differences are the app's dither.

At fit (app 14%, Photoshop 5.76%) the averages differ (app R 197, G 185, B 134; Photoshop R 194, G 181, B 123 over an 8 × 10 grid). This is the reduced levels averaging in linear light (as the design asks, and as R5-M1 relies on) where Photoshop's zoomed-out preview averages encoded values, which darkens fine grain; the grain is strongest in the blue layer. Not a colour error.

## Task 13b: window and tiled viewer, checks by hand

### In plain English

The viewer was tried by hand on the Windows laptop and everything worked: the photo is sharp at 100%, no lines appear between the tiles while zooming, the long film strip pans and zooms smoothly, and every way of opening, zooming and panning does what it should.

### Windows

Laptop (AMD Ryzen 5 5500U, AMD Radeon integrated graphics, Vulkan), built-in 1920×1080 display at 150 % scaling, Windows 11 Home, 2026-11-13, commit `c1fd4ea`, `cargo run -p pe-app`. Checked by Ste at the screen (plan, Task 13b step 4):

| Check | Result |
|---|---|
| `35mm-colour/Few.tif` at 100% (Ctrl+1) | Sharp |
| Zooming slowly between 30% and 95% over sky or film base | No seams |
| `souped-bw/22 - …_2.tif` (23,651 × 3,021 strip): fit, zoom in, pan end to end, zoom in and out | Smooth; no blank, stale or patchy tiles |
| Open button; drag-and-drop | Work |
| Ctrl+0, Ctrl+1, Ctrl+plus / minus | Work |
| Scroll-wheel zoom about the pointer | Works |
| Space-drag and middle-drag pan | Work |

### macOS

Checked by screenshots (handover, decision 25): seams measured absent at fit, the HDRi RAW and the strip open with their notices, and the nearest-filtering path shows exact values with no blended pixels.

## First milestone gate: open → edit → save → close → reopen

### In plain English

The part of the app that decides when to save, when a photo may be left, when the window may close, and what happens when a scan or its edits file has changed, now exists and has been driven through every awkward sequence the three reviews asked for: 46 scenarios, each run against real files on disk with no window. All 46 pass on the Windows laptop, repeatedly. On real scans the first save (which also checks the whole scan file and makes the small preview) takes about a tenth to a fifth of a second, and reopening a photo takes the same time as opening it the first time.

To be sure the scenarios can fail, three of the rules were broken on purpose, one at a time (saving while it is still uncertain the edits belong to the scan; reopening a photo from the disk instead of from a save still on its way; taking back a failed save for a photo that is being left). Each break was caught by between one and seven scenarios, and the code was then put back.

Still to come for this gate: the same tests on the Mac (CI runs them on both systems on every push).

### What was run

```
cargo test -p pe-app --test persistence
cargo test -p pe-app --test persistence -- --ignored --nocapture
cargo test --workspace
```

`tests/persistence.rs` drives a real `Session` with the real `Worker`, `SaveQueue`, `DiskWriter` and `pe_sidecar`, in a temporary folder. Its hooks only hold back or fail a step that really runs (a named step of the disk writer, a kind of worker job, creating a file in a named folder). The autosave's clock is the test's own; everything on another thread is waited for.

### Windows

AMD Ryzen 5 5500U, Windows 11 Home, rustc 1.99.1, measured 2026-11-13.

- `persistence.rs`: **46 of 46 pass**, in about 1.5 s, six runs in a row with no failure.
- Whole workspace: **300 pass, 2 ignored** (the near-black measurement of Task 5 and the timing run below). `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo deny check licenses` pass.
- Every acceptance test named in the plan's milestone table that belongs to Task 14 is present under the plan's name. Of Task 14's other tests, only `close_with_an_export_running` is missing: it needs Task 16.

Timings, through the `Session` (`sample_first_save_and_reopen_timings`), on copies of three samples in a temporary folder; the samples themselves are not touched. Test build (optimised), file already in the system's cache, five runs, median:

| Sample | Open (s) | First save (s) | Reopen (s) |
|---|---|---|---|
| `35mm-colour/Edited.tif` (53 MB, 16-bit LZW) | 0.49 | 0.09 | 0.49 |
| `120-colour/EDITED.tif` (103 MB) | 0.14 | 0.15 | 0.14 |
| `35mm-colour/64_Bit_HDRi_RAW.tif` (113 MB, with infrared) | 0.15 | 0.09 | 0.14 |

"First save" is from the moment the save is handed over to the moment it is on disk and acknowledged: the whole-file hash of the scan, the 256 px preview and the write. It does not include the half second the app waits after the last change before saving. "Reopen" is opening the photo again after another one, with its edits read back and trusted.

### Found while writing the tests

- **A save that is still on its way keeps the photo's smallest level in memory** (for its preview), as the plan says it would: at most 512 px a side. With a memory budget of exactly one scan, the next photo cannot load until that save finishes or the worker's wait (5 s) runs out. With the real budget (2 GiB) this cannot matter; the test `photo_released_for_memory_was_already_saved` allows for it in its budget.
- **Stale rebuild results are stopped twice:** the worker never reports a rebuild that was replaced, and the session would ignore it anyway. The tests show the outcome, not which of the two stopped it.

### macOS

Not yet run by hand. CI's macOS job runs the same 46 tests.

## Task 17: sample checks, golden renders and speed

### In plain English

Three small made-up pictures are now exported by the app and compared, sample by sample, with copies saved in the project. If the Mac and the Windows laptop both match those copies, the two computers draw photos the same way. On the Mac they match exactly.

All 21 sample scans pass the fuller check: each opens, is recognised as the right kind of scan, shows the right notice (or none), draws on screen, exports a small 16-bit TIFF that reads back correctly, and is left byte for byte unchanged.

On the Mac, every photo opens and becomes sharp on screen in under a second, and the made-up 300 MB 120 file uses about 400 MB of memory. Exporting a full-size 120 frame took about 7.5 seconds, which on the laptop (about three times slower at this kind of work) would have been 21 to 24 seconds against a 30 second target: the closest of all the targets. At Ste's request the export was then sped up: it now shares its work across all the processor's cores, and the same export takes 2.4 seconds on the Mac. The files it writes are byte for byte the same as before. The laptop's figures are the ones that count. They are measured (Windows, below): every one is inside its target, and the same 120 export takes 4.8 seconds there.

### Golden renders (step 0)

`crates/pe-engine/tests/golden.rs`, files in `crates/pe-engine/tests/golden/`. Each case is a generated 96×64 scan, opened with the document a first opening starts with (`classify`, `Auto` profile), exported as 16-bit LZW TIFF and compared with the committed file, ±2 of 65535 per sample, plus size, channels, depth and the embedded profile.

| Golden file | Scan | Document | Export | Notice |
|---|---|---|---|---|
| `srgb8_to_adobe16.tif` | 8-bit RGB, sRGB embedded | as opened | original size, Adobe RGB | none |
| `adobe16_cw_resized.tif` | 16-bit RGB, Adobe RGB embedded | one turn clockwise | 72 px long edge (48×72), source profile | none |
| `gray8_untagged.tif` | 8-bit grey, no profile | as opened | original size, source profile (Gray Gamma 2.2) | Gray Gamma 2.2 assumed |

macOS (M1 Pro), debug and release: all three match with a largest difference of **0**. Windows: to run (`cargo test --release -p pe-engine --test golden`).

The files are replaced only on purpose, in a reviewed commit: `PE_REGEN_GOLDEN=1 cargo test -p pe-engine --test golden`.

### Every sample (steps 1, 2 and 6)

`cargo test --release -p pe-engine --test samples -- --nocapture`. For each file: structure and pages as in Task 6b; scan type from `classify` and the notice from `resolve_input_profile` against the plan's table; a display tile from level 2 drawn for an sRGB screen (not one flat colour); an export from level 0 alone at 512 px on the long edge, 16-bit LZW, read back with the right size, depth, channels and sample count; and every file hashed before and after the whole run.

macOS, 14 November: **all 21 pass** (26 s in release). Every scan type and notice is as the plan's table says: the HDRi RAW is a raw negative with the "not converted" notice; every grey scan has the Gray Gamma 2.2 notice; every colour scan has its own profile and no notice. Windows: to run.

### Speed and memory (step 3)

`cargo run --release -p pe-engine --example open_bench -- <file> --export <out.tif>`; the export is the "TIFF 16-bit (print / archive)" preset (16-bit LZW, original size, the scan's own profile), from level 0 alone. The synthetic 120 HDRi RAW is made with `cargo run --release -p pe-engine --example make_hdri_raw -- <out.tif>` (5400×6800, 318 MB). "Open to sharp" is read from the app's `--debug` readout.

macOS (M1 Pro, 32 GB), 14 November:

| File | Load (open to all levels) | Open to sharp in the app | Export, 16-bit TIFF | Peak memory (`open_bench`) | Photo buffers |
|---|---|---|---|---|---|
| `35mm-colour/Lots.tif` (2285×1517, 8-bit) | 0.05 s | 0.38 s | 0.7 s → **0.25 s** | 31 → 67 MB | 14 MB |
| `120-colour/BAD.tif` (5373×6793, 8-bit LZW) | 0.71 s | 0.91 s | 7.6 s → **2.4 s** | 180 → 287 MB | 146 MB |
| `35mm-colour/64_Bit_HDRi_RAW.tif` (4569×3018, 16-bit) | 0.03 s | | 3.1 s → **1.0 s** | 174 → 249 MB | 138 MB |
| `souped-bw/22 - …_2.tif` (23651×3021, grey) | 0.03 s | | 9.5 s → **3.1 s** | 142 → 233 MB | 95 MB |
| synthetic 120 HDRi RAW (5400×6800, 16-bit) | 0.07 s | 0.31 s | 7.4 s → **2.4 s** | 406 → 504 MB | 367 MB |

Where a cell has two figures, the first is before the export was sped up (`c73d929`) and the second after (`575686d`).

Against the targets (design section 13, all **on the laptop**): open a 35mm 8-bit scan to sharp, under 2 s; a 120 HDRi RAW, under 6 s; export a 120 frame as 16-bit TIFF, under 30 s; peak memory with a 120 HDRi RAW open, under 2.5 GB. The Mac is well inside every one. The laptop column is still to be measured.

**The export is the one to watch.** A profile of the `BAD.tif` export on the Mac shows the main thread busy throughout: about half its time converting rows to the output profile (Little CMS float transforms, which evaluate the profile's curves with `pow` for every sample) and about a third compressing strips (LZW); the threads that render bands are mostly waiting for it. On the same kind of one-thread work the laptop has measured 2.8 to 3.1 times slower than the Mac (Task 6b: `BAD.tif` loads in 2.0 s against 0.71 s, `Edited.tif` in 0.72 s against 0.23 s), which put this export at about 21 to 24 s there: inside the 30 s target, with less room than any other figure.

**Sped up, 14 November (`575686d`), at Ste's request.** The output conversion and the compression now run on every core:

- resized rows are converted to the output profile 64 at a time, a row per task;
- the TIFF sink hands the writer up to 8 whole strips at once (within 32 MB), quantised a row per task, with the 8-bit dither still using each row's own number;
- the writer compresses the whole strips it is given in parallel and writes them in order. This adds `rayon` to `pe-io`; it was already in the workspace, so the licence list is unchanged.

Every row is still worked on its own, so the file cannot depend on how the work is shared out. `BAD.tif`, the strip and the HDRi RAW sample were exported before and after the change: the files are identical byte for byte. Two new tests hold this:

- `export_rows_match_one_row_at_a_time` compares a 701-row export (8- and 16-bit, colour and grey, grey written as colour) with rows rendered, converted and quantised one at a time. It was shown to fail when the dither's row number is wrong.
- `tiff_is_the_same_however_the_rows_arrive` checks the writer gives the same file whether rows arrive one at a time, in odd bands or all at once.

Peak memory is about 100 MB higher (the strips waiting and their compressed copies), far inside the 2.5 GB target.

The laptop estimate no longer follows from the one-thread ratio: the work is now shared across its cores. It can only be faster than the old 21 to 24 s, and the laptop measures it.

**One thing to watch:** the export now keeps every core busy for its few seconds, and the viewer's tile threads share them. Dragging while a big file exports is part of the laptop checks (PLAIN item 10, step 4).

### Side by side with Preview (step 6, Mac)

14 November: Ste opened `souped-colour/10 - Fujichrome Provia - RR_14 - Copy (2).tif` in the app (release build) and in Preview, side by side on the Mac's own screen. Colours match, and at 100% the app's picture is as crisp as Preview's. Passed.

### Windows

**In plain English:** every check passes on the laptop, all inside their targets. The PC draws the golden pictures exactly as the Mac does (no difference at all), all 21 samples pass, and cyanoneg takes the app's export without complaint. A full-size 120 export, once the closest to its 30-second target, took 10.5 s before the speed-up and takes 4.8 s after it, and the files are byte for byte the same. Opening is quick (the big made-up file is sharp in about a second), dragging runs at 60 frames a second, still 60 while a big export runs, and memory is about 1.2 GB at worst against 2.5 GB. One step could not be done as written: OneDrive is not running on this PC, so the ten turn-and-close tries were done in an ordinary folder.

14 November, laptop (8 GB, AMD graphics, 1920×1080 at 150%), release builds. Most checks were run at `592c807`; after the export speed-up arrived they were repeated at `269fd9e` for everything the change touches (the four gates, golden and samples, every export timing, the in-app export, dragging and switching during an export). Done by Billy, driving the app (clicks, keys and screenshots); every figure below was read from the app's `--debug` readout, the speed tool or the system.

**Gates at `269fd9e`:** fmt, clippy and licences pass; `cargo test --workspace`: **479 passed, 0 failed, 2 ignored** (477 before the speed-up's two new tests).

**Golden renders (step 0):** `cargo test --release -p pe-engine --test golden`: all three match with a largest difference of **0**, as on the Mac, before and after the speed-up. Windows and macOS render alike.

**Every sample (steps 1, 2 and 6):** `cargo test --release -p pe-engine --test samples -- --nocapture`: **all 21 pass** (26 s), before and after the speed-up; scan types, notices, pages and sizes as on the Mac; "21 samples opened; all are byte for byte as they were".

**Speed and memory (step 3),** `open_bench --export` (16-bit LZW, original size, the scan's own profile). The files had been read recently, so loads are from the system's memory cache (Task 6b has cold figures). Two figures in a cell are before (`592c807`) and after (`269fd9e`) the speed-up; the exported files from the two runs are **identical byte for byte** for all five:

| File | Load | Export, 16-bit TIFF | Peak memory | Photo buffers |
|---|---|---|---|---|
| `35mm-colour/Lots.tif` | 0.05 s | 1.0 s → **0.47 s** | 32 → 60 MB | 14 MB |
| `120-colour/BAD.tif` | 0.87 s | 10.5 s → **4.8 s** | 180 → 246 MB | 146 MB |
| `35mm-colour/64_Bit_HDRi_RAW.tif` | 0.07 s | 4.7 s → **2.3 s** | 168 → 229 MB | 138 MB |
| `souped-bw/22 - …_2.tif` | 0.06 s | 9.2 s → **4.1 s** | 140 → 208 MB | 95 MB |
| synthetic 120 HDRi RAW (`make_hdri_raw`, 318 MB) | 0.19 s | 9.7 s → **4.1 s** | 400 → 464 MB | 367 MB |

The 120 export (target 30 s) was already inside target before the speed-up: 10.5 s, about 1.4 times the Mac's 7.6 s rather than the 3 times forecast. After it, 4.8 s: about twice the Mac's 2.4 s, as the laptop has fewer cores.

**In the app (step 4),** `pe-app --debug`:

| Check | Target | Result |
|---|---|---|
| Open to sharp, `Lots.tif` | under 2 s | **0.33 s** (0.23 s on a later opening) |
| Open to sharp, synthetic 120 HDRi RAW | under 6 s | **1.02 s** on the first opening after start-up; 0.39 to 0.41 s later |
| Dragging at 100% on the synthetic file (middle button; a serpentine pan across the whole picture, 60 tiles drawn) | 30 frames a second or more | **60 to 63 frames a second**, longest gap 18 to 27 ms |
| Dragging at 100% while the synthetic file exports (new code; TIFF preset, LZW) | 30 frames a second or more | **61 frames a second**, longest gap 28 ms; new tiles kept being drawn (24 → 36) during the export; the export took **3.6 s** in the app |
| Memory, synthetic file at 100% after panning across it | under 2.5 GB | peak working set **824 MB**; GPU shared 166 MB + dedicated 122 MB: about **1.1 GB** in all |
| Rapid switching, as written: right arrow held 20 s in a folder with the synthetic file and the three largest samples (`64_Bit_HDRi_RAW`, `OK_WITH_NEWTON`, `120-colour/EDITED`) | peak under 2.5 GB; 5 s after, within 10% of that photo opened on its own | peak **669 MB** + GPU 288 MB; 5 s after: **395 MB**, the same photo on its own **395 MB**; open to sharp 0.25 s |
| Rapid switching, harder: the same folder, right and left arrows held alternately for 1 s each over 20 s (the strip stops at its ends, so holding right alone gives only three switches) | as above | peak **679 MB** + GPU 288 MB; 5 s after: **389 MB**, the same photo on its own **388 MB**; open to sharp 0.27 s |
| The harder run while the synthetic file exports, new code (TIFF preset, LZW) | as above | peak **948 MB** + GPU 288 MB, about **1.2 GB**; 5 s after: **392 MB**; open to sharp 0.25 s; the export finished normally in **3.7 s**. (The same run on the old code: peak 907 MB, 5 s after 390 MB, export 7.5 s uncompressed, the automation's click having unticked LZW) |
| First save: turn, then time until the `.pedit` exists | report if over 3 s | `Lots.tif` **0.66 s**; synthetic file **0.83 s** (both include the 0.5 s autosave wait and the whole-file hash) |
| Close at once after a first turn | report if over 3 s | `Lots.tif` **0.22 s**; synthetic file **0.31 s**; the turn was in the edits file both times (`quarter_turns: 1`) |
| "Checking this scan…": an edited copy with its `.pedit` and a new modified time | record | the check took under 0.6 s on the synthetic file (Export greyed out from the opening at about 0.35 s, available again by 0.65 s, then "Saving…" as the new date was written); too short to catch on `Lots.tif`. The copy had just been made, so the file was in the system's memory cache: a cold read would add the disk's time |
| Turn and close within the same second, ten times, reopening each time (synthetic file) | right number of turns every time | **10 of 10 right** (1, 2, 3, 0, 1, 2, 3, 0, 1, 2); each close took 0.19 to 0.33 s. **Done in an ordinary folder, not OneDrive:** OneDrive is not running on this PC, so its folder does not sync and would have behaved the same. The OneDrive half of this step is skipped for now, at Ste's choice |

Smoothness is judged by the numbers here (60 frames a second with no gap over 29 ms, export or not); Ste has not judged it by eye.

**Note (14 November, round 6, R6-M2):** the longest-gap figures above came from a readout that showed every gap shorter than one second but could not show a stall of one second or more. They stand for gaps under a second; they do not show that no longer stall happened. The readout is fixed (`977ac83`); the two drag checks are to be read again on the laptop (handover step 9). **Read again on the laptop, 14 November at `d364d81`, with the corrected readout:** dragging the synthetic file at 100%, **60 to 61 frames a second, longest gap 18 to 42 ms**; dragging while it exports (TIFF preset, LZW, 3.2 s), **61 to 62 frames a second, longest gap 26 ms mid-export and 59 to 64 ms around the export's end**. No stall near a second. Readings taken with the pointer kept on screen: two earlier ones (20 and 34 frames a second, gap 252 ms) came from the automation pushing the pointer against the screen edge, where the app idles at the readout's 250 ms repaint.

**One question for the Mac:** "tiles skipped" stayed at **0** through every switching run, while the plan expects it to be large during the key-hold. Tiles drawn rose normally (104 to 116 over a run). Memory and timings are fine, so it looks like the one-load-at-a-time design means no tiles are ever requested for a photo that is about to be left, rather than a fault; worth confirming and, if so, changing the plan's expectation.

**Answered on the Mac (14 November), from the code:** 0 is what this design gives. It is not a fault. `tiles_skipped` counts one thing only: a tile already handed to the tile pool that finds, when it starts, that its photo has gone or its generation is old (`render_tile` in `pe-app/src/worker.rs`). Stale work is mostly stopped earlier, and those cases are not counted:

- `want_tiles` replaces the whole wanted list when the generation changes, so tiles only wanted, and not yet handed to the pool, are dropped uncounted.
- A new photo's tiles are only asked for once it has loaded, and only one load runs at a time.
- At most 32 tiles are in flight, each drawn in a few milliseconds. By the time the next photo has loaded (0.25 s or more for these files), the previous photo's tiles in the pool have long finished.

So a tile is almost never in the pool's queue at the moment the generation changes, and there is nothing for the counter to count. The memory figures above show that nothing piles up. The check on starting is proved separately by `a_tile_started_for_an_old_generation_is_not_drawn`, which pauses the pool so that queued tiles do go stale, and finds `tiles_skipped > 0`.

The plan's expectation ("`tiles_skipped` should be large") was wrong. It should have said that tiles drawn stay small and memory stays bounded, which is what was measured. The plan's step 4 now says so. This was not re-run by hand on the Mac, where key presses can't be sent to the app; it rests on the code, the unit test and the laptop's figures.

**Seen on the way, not faults:** the made-up file's thumbnail is a flat grey box once it has an edits file. Its fine stripes average to grey when shrunk (the edits file's own preview is the same grey); before it had an edits file the strip showed the TIFF's own small page instead. And with a long folder path the export window is wider, so its controls move; the automation's mis-click above came from that.

**Cyanoneg (step 5):** `Lots.tif` exported with *For cyanoneg*: 2835×1882, 16-bit, uncompressed, sRGB, 360 ppi. `python -m cyanoneg.pipeline <export> --profile linear` (in `Desktop\Claude\Cyanotype`, its own `.venv`): "1 of 1 negatives written", no colour-space error; the negative is 2835×1882, 16-bit, the same size as the export. **Pass.** (Done at `592c807`; the speed-up leaves the files byte for byte the same.)
