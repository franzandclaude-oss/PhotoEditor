# Stage 2: measured results

Started 15 November 2026 with Task 9. Each section has a plain-English part first.

## Task 9: redraw speed on the real drag path

### In plain English

A slider will send about 60 changes a second. Billy's test drive makes exactly those changes, on the app's real drawing path, and counts how many reach the screen each second. The target is at least 30 a second on the Mac and 15 on the laptop, at the whole-photo view. On the Mac it is 6.4 a second for the colour scans with several tools on, 10 to 12 with Levels alone, and 20 for the long black-and-white strip: the Mac misses its target. The target is not changed. On the laptop it is about 5 a second with several tools, 8 with Levels alone and 12 for the strip, against its target of 15: missed too. Now the way to speed it up is chosen.

### What was run

`cargo run --release -p pe-app --example redraw_bench -- <scan> [--levels-only] [--no-histogram]`: a 1920 × 1080 window at fit, sRGB screen, the app's worker and the viewer's own tile logic (`TileView`) with no GPU. The master Levels gamma changes 60 times a second for 5 s through `PhotoState::edit`; frames at 60 Hz, at most 8 tiles uploaded a frame; a tone stage built for every change; a stand-in histogram pass after each edit drawn. "Full" tone: balance, Levels, a master curve, saturation and vibrance. Toned exports: `cargo run --release -p pe-engine --example open_bench -- <scan> --export <out.tif> [--tone]` (16-bit LZW, original size), three runs each.

### macOS (15 November, at `7852306`; 10 cores, 9 drawing tiles)

| Scan, fit view | Tone | Edits drawn a second | Median edit to drawn | Full redraw, toned / no tone | Stage's share | Stage alone, one core |
|---|---|---|---|---|---|---|
| `35mm-colour/Lots.tif`, 2285×1517, level 0, 15 tiles, 3.47 Mpx | full | 6.4 (31 of 32 at the coarser level) | 150 ms (coarser) | 303 / 107 ms | 65% | 352 ns/px |
| | Levels only | 12.0 (59 of 60 coarser) | 83 ms (coarser) | 166 / 105 ms | 36% | 104 ns/px |
| `120-colour/BAD.tif`, 5373×6793, level 2, 12 tiles, 2.28 Mpx | full | 6.4 (31 of 32 coarser) | 150 ms (coarser) | 180 / 74 ms | 59% | 347 ns/px |
| | Levels only | 9.8 (none coarser) | 100 ms | 105 / 72 ms | 32% | 103 ns/px |
| `souped-bw/22 - … Nico_2.tif` (the strip), 23651×3021 grey, level 3, 6 tiles, 1.12 Mpx | full | 19.8 | 50 ms | 64 / 53 ms | 16% | 45 ns/px |
| | Levels only | 20.0 | 50 ms | 62 / 54 ms | 12% | 35 ns/px |

- **Stage build** (`ToneStage::new`, 300 per run): median 0.5 to 2.1 µs, longest 5 to 43 µs.
- **Histogram stand-in:** 0.9 to 1.4 s each (full tone, colour scans), 0.4 to 0.5 s (Levels only), 50 to 65 ms (the strip). Without it the drag's rate changes by at most 0.4 a second.
- **Toned exports:** `BAD.tif` 5.9 s toned, 2.4 s untoned (peak 320 MB / 282 MB; 271 MB / 138 MB written). The made-up 120 HDRi (`make_hdri_raw`, 5400×6800): 5.9 s toned, 2.4 s untoned (peak 524 MB / 501 MB).
- **Against the target (30 a second):** missed on all three. Why, in the handover ("What Task 9 did"): the stage's own cost, the screen conversion that was already stage 1's risk, one tile being the smallest piece of work (about 100 ms with the full tone), and at least two frames per redraw.

### macOS, after the review fixes (15 November, at `c75987d` with `--viewport`)

The bench was run again at 1920 × 1080 and at the Mac's own viewer size. The window opens at 1280 × 860 points; the viewer is about 1280 × 676 of them (less the thumbnail strip's 154 and the top bar's ~30); the Retina screen has 2 pixels a point, so **2560 × 1350** physical pixels. At that size each sample fits at the same pyramid level as at 1920 × 1080, so the same tiles are drawn.

| Scan | Viewer | Full tone: edits a second (coarser) | Levels only: edits a second (coarser) |
|---|---|---|---|
| `Lots.tif` | 1920×1080 (64%, level 0) | 6.4 (31 of 32) | 11.6 (56 of 58) |
| | 2560×1350 (80%, level 0) | 6.4 (31 of 32) | 11.6 (55 of 58) |
| `BAD.tif` | 1920×1080 (14%, level 2) | 6.6 (32 of 33) | 9.6 (none) |
| | 2560×1350 (18%, level 2) | 6.6 (32 of 33) | 9.6 (none) |
| the strip | 1920×1080 (7%, level 3) | 20.0 (none) | 20.2 (none) |
| | 2560×1350 (10%, level 3) | 19.8 (none) | 21.0 (none) |

Full redraws, the stage's share and ns/px are as in the first table within 2%; stage builds median 0.3 to 2.0 µs, longest 3.6 to 54 µs.

### Windows (15 November, at `62b1fde`; AMD Ryzen 5 5500U, 12 threads, 11 drawing tiles; 8 GB)

| Scan, fit view | Tone | Edits drawn a second | Median edit to drawn | Full redraw, toned / no tone | Stage's share | Stage alone, one core |
|---|---|---|---|---|---|---|
| `35mm-colour/Lots.tif`, level 0, 15 tiles, 3.47 Mpx | full | **4.8** (23 of 24 at the coarser level) | 200 ms (coarser) | 420 / 160 ms | 62% | 447 ns/px |
| | Levels only | **8.0** (39 of 40 coarser) | 117 ms (coarser) | 247 / 149 ms | 39% | 170 ns/px |
| `120-colour/BAD.tif`, level 2, 12 tiles, 2.28 Mpx | full | **5.0** (24 of 25 coarser) | 184 ms (coarser) | 240 / 96 ms | 60% | 442 ns/px |
| | Levels only | **8.2** (40 of 41 coarser) | 117 ms (coarser) | 148 / 96 ms | 35% | 168 ns/px |
| `souped-bw/22 - … Nico_2.tif` (the strip), level 3, 6 tiles, 1.12 Mpx | full | **12.2** (none coarser) | 83 ms | 70 / 54 ms | 23% | 74 ns/px |
| | Levels only | **12.0** (none coarser) | 83 ms | 67 / 57 ms | 15% | 60 ns/px |

- **No edit drawn with a part missing** in any run. Opening: `Lots.tif` 0.06 s, `BAD.tif` 0.87 s, the strip 0.10 s.
- **Stage build:** median 1.9 to 5.6 µs, longest 16 to 147 µs.
- **Histogram stand-in:** 2.0 s (`Lots.tif`, full), 1.2 s (`BAD.tif`, full), 1.0 / 0.6 s (Levels only), 110 to 126 ms (the strip).
- **Toned exports** (median of three; peak resident memory): `BAD.tif` **10.2 s** toned (10.0, 10.2, 10.4; peak 258 MB; 271 MB written), **5.1 s** untoned (4.9, 5.1, 5.5; peak 246 MB; 138 MB). The made-up 120 HDRi: **8.7 s** toned (8.5, 8.7, 8.9; peak 467 MB; 127 MB), **4.7 s** untoned (4.5, 4.7, 5.1; peak 465 MB; 113 MB). All within the 30 s target. (Stage 1's 21 to 24 s for the HDRi was before the export speed-up of `575686d`.)
- **Against the target (15 a second on the laptop): missed on all three**: 4.8 and 5.0 with the full tone on the colour scans, 8.0 and 8.2 with Levels alone, 12 for the strip. Recorded, not relaxed. The colour scans' stage costs about 1.3 times the Mac's per pixel (447 against 352 ns/px).
- **In the app** (`pe-app --debug samples\120-colour\BAD.tif`): opens, fits, sharp in 1.11 s; tiles drawn 4, failed 0; the two new lines read "edits drawn: 0 in the last second" and "edits drawn with a part missing: 0 in the last second".
