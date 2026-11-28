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

## Task 9 Step 4: speeding up the redraw (Mac)

### In plain English

Billy tried the three ways of speeding up the drag that were agreed, one at a time, measuring before and after each on the same Mac with the same test drive. **The faster way to convert for the screen** made the screen part about four times faster: with no tone a whole fit view is now drawn in about 25 ms instead of 80 to 110, and the long strip now reaches the screen's own limit of 60 a second. **The cheaper tone sum** (a cube root in place of a power) turned out no faster inside the real tone work, so it was not kept. **Sharing each square's rows among the processors** more than doubled the colour scans with several tools on (35mm: 8 to 19 a second). Even so, the Mac's target of 30 a second is still missed with several tools on (19 and about 10 to 18), and Levels alone is at 14 to 17. Drawing half detail from the start of every drag (tried, not kept) gives 46 to 48 a second with Levels alone, but still only 20 and 26 with several tools. You decide what comes next before any panel is built.

### What was run

As before (`redraw_bench`, 1920 × 1080 at fit, the full tone and `--levels-only`, histogram stand-in on), each line once, on the Mac (10 cores, 9 drawing tiles), 16 November, with nothing else heavy running. "Full" is balance, Levels, a master curve, saturation and vibrance. The screen is sRGB unless it says otherwise.

### Edits drawn a second

| Scan | Tone | Baseline (`9bd37c3`) | + fast display (`d171724`) | + cheaper encode (tried, not kept) | + rows in bands (`58e6213`) | + coarser first in every drag (tried, not kept) |
|---|---|---|---|---|---|---|
| `35mm-colour/Lots.tif` | full | 6.4 (31 of 32 coarser) | 8.4 (41 of 42) | 8.2 | **19.0** (94 of 95) | 19.6 (all) |
| | Levels only | 12.0 (59 of 60) | 12.8 (none) | 12.4 | **13.8** (none) | 47.8 (all) |
| `120-colour/BAD.tif` | full | 6.4 (31 of 32) | 8.4 (39 of 42) | 8.2 | **9.8** (15 of 49); 17.6 in another run (71 of 88) | 26.0 (all) |
| | Levels only | 10.0 (none) | 17.4 (none) | 17.6 | **17.2** (none); 17.8 in another run | 45.2 (all) |
| the strip (`souped-bw/22 - … Nico_2.tif`) | full | 19.8 | 59.2 | 59.6 | **58.8** | 59.0 (all coarser) |
| | Levels only | 19.4 | 59.8 | 59.8 | **59.6** | 59.8 (all coarser) |

In brackets: of the edits drawn, how many at the coarser level. 60 a second is the frame rate, so the strip is now at the ceiling.

**`BAD.tif` with the full tone is two-faced** after the bands: a sharp redraw takes about 133 ms, just under the 150 ms that makes the drag go coarser (`SLOW_REDRAW`). In a run where it stays under, it draws sharp at about 7 a second; once one redraw goes over, it draws coarser at about 34 ms each, and the rate is near 18. Two runs gave 9.8 and 17.6.

**Median edit to drawn** (bands): Lots 50 ms coarser (full), 67 ms sharp (Levels only); BAD 133 ms sharp and 34 ms coarser (full), 52 to 56 ms sharp (Levels only); the strip 16.7 ms (one frame).

**Full redraw with no tone** (the screen part, Little CMS against the fast path): Lots 111 → 27 ms, BAD 80 → 22 ms, the strip 59 → 21 ms (then 24, 20 and 17 ms with the bands). Toned, single redraw: Lots 310 → 241 → 201 ms, BAD 188 → 153 → 144 ms with the full tone; 175 → 102 → 91 ms and 114 → 72 → 67 ms with Levels alone. The tone stage is now 67 to 90% of a toned redraw of the colour scans.

### Lever by lever

1. **Fast display path** (`d171724`, then `1e5c7f3` re-baselining the display-tile hashes). Little CMS's float transform cost 80 to 150 ns a pixel; the fast path 8 to 14. On the Mac's own screen profile (`--screen`, "Color LCD") the figures are the same within noise: Lots 8.2 / 12.0, BAD 8.2 / 17.0, the strip 57.8 / 58.8, and the bench says "fast display on". Its accuracy against Little CMS, before rounding, on a 64³ grid over −0.1..1.2: under 0.05 of an 8-bit step on every RGB profile in macOS's own folder (0.041 at worst, Rec. 709), and at most 0.027 on the app's sRGB and Display P3, the made-up calibrator profile, and the Mac's "Color LCD" (0.027 colour, 0.008 grey); after rounding and dither, display tiles of the five golden documents are within 1 everywhere, with 0 to 1,629 values in 5.1 million one step apart.
2. **Cheaper encode** (tried, not kept). `x^(1/2.4)` as `c·√√c` with `c` a cube root. Rust's `f64::cbrt` calls each system's own maths library (macOS's libm, Windows' UCRT), which is not promised to give the same bits, so Billy wrote the cube root in plain arithmetic (a guess from the bits, then three Halley steps; within 3 ulps of `cbrt`, within 10 ulps of `powf`). On its own, in a loop, it was 1.5 to 2.3 times as fast as `powf`; **inside the tone stage it was not faster**: the stage alone on one core went from 350 to 381 ns/px (full tone, Lots) and 105 to 106 (Levels only), and the drag figures did not move. So it was dropped. With it, both tone goldens were still exact (largest difference 0) and every tone test passed. The other tone maths was left alone.
3. **Rows in bands** (`58e6213`). Each tile's rows in bands of 32, on the pool's free threads. On its own this made `BAD.tif` with Levels alone *slower* (17.4 → 15): a thread waiting for the rest of its own tile took up a whole tile queued in the pool, and finished its own late. So the worker now hands a tile to the pool only when a thread is free for it; that alone (without bands) changes nothing, and with the bands it gives the figures above. The in-place three-to-three tone step was not tried: the stage's own sums are the cost, not its buffers.
4. **Coarser first in every drag** (plan step 4.6; tried, not kept, `self.slow` taken as always true during a drag). Every edit is then drawn at half detail until the drag pauses, the strip included (which did not need it). Levels alone then meets 30 on the Mac (47.8 and 45.2); the full tone does not (19.6 and 26.0).

### Against the target (30 a second on the Mac)

Still missed with the full tone on the colour scans (19.0 and 9.8 to 17.6) and with Levels alone (13.8 and 17.2 to 17.8); met on the strip. With coarser-first, Levels alone would meet it and the full tone would not. Not relaxed. What is left is the tone stage itself (about 350 ns a pixel with the full tone, mostly `powf` in the exact Levels, encode and saturation paths) and, at the sharp level, the 8-tile upload limit (two frames for Lots' 15 tiles). Plan step 4.7: Ste decides before panels.

### The screens' profiles

- **Ste's Mac** ("Color LCD", the built-in Retina screen, read from the screen as the app reads it): ICC v2.1, display class, **matrix and curves** (its colorants are Display P3's), **no lookup tables**, each curve **sampled** at 1,024 points (the sRGB curve: 0, 5, 10, 15 … 65535), **black zero**. Its white tag says D65, which the relative intent doesn't use; Apple's own extra tags (`vcgt`, and three `para` copies of the sRGB curve) Little CMS ignores. **The fast path takes it.**
- **The PC** ("sRGB Color Space Profile.icm", Windows' built-in): from what is known of that file, ICC v2.1, matrix and curves, three 1,024-point sampled sRGB curves, a black-point tag of zero (which Little CMS doesn't use), no lookup tables: the same kind as the Mac's, so the fast path should take it. **Not yet seen on the PC**: the handover's PC step 9 checks it with `--debug` and with `redraw_bench --screen`.

### After the review of step 4 (Mac, 16 November, at `29c8172`)

The review asked for the fast path to back its promise with a worked-out bound (it now refuses screens with clipped whites, flat stretches or jumping curve pieces, and works its matrix out in f64), for other jobs to leave the tile pool, and for small fixes. The same bench, once each:

| Scan | Full tone | Levels only |
|---|---|---|
| `Lots.tif` | 19.0 (94 of 95 coarser) | 14.0 |
| `BAD.tif` | 11.6 (31 of 58 coarser); 7.8 in another run (none coarser) | 17.4 |
| the strip | 59.6 | 49.6; 59.8 in two more runs |

Within noise of the figures before the review. Full redraw with no tone: 29, 22 and 13 ms; stage alone 351, 349 and 45 ns/px (full tone), as before.

### Windows (16 November, at `5647302`; AMD Ryzen 5 5500U, 12 threads, 11 drawing tiles; 8 GB)

The same bench at 1920 × 1080, release, nothing else running. Each run once with the built-in sRGB screen and once with `--screen "C:\Windows\System32\spool\drivers\color\sRGB Color Space Profile.icm"`; both said "screen sRGB IEC61966-2.1: fast display on".

| Scan, fit view | Tone | Edits drawn a second (built-in / PC profile) | Median edit to drawn | Full redraw, toned / no tone | Stage's share | Stage alone, one core |
|---|---|---|---|---|---|---|
| `35mm-colour/Lots.tif`, level 0, 15 tiles, 3.47 Mpx | full | **13.4 / 13.8** (66 of 67, 68 of 69 coarser) | 67 ms (coarser) | 233 / 17 ms; 228 / 20 ms | 93%; 91% | 481; 501 ns/px |
| | Levels only | **9.8 / 9.8** (none coarser) | 100 ms | 87 / 16 ms; 92 / 20 ms | 82%; 78% | 187; 185 ns/px |
| `120-colour/BAD.tif`, level 2, 12 tiles, 2.28 Mpx | full | **19.0 / 18.8** (94 of 95, 93 of 94 coarser) | 50 ms (coarser) | 145 / 11 ms; 148 / 14 ms | 92%; 91% | 491; 489 ns/px |
| | Levels only | **14.4 / 14.2** (none coarser) | 67 ms | 58 / 11 ms; 62 / 14 ms | 81%; 78% | 183; 183 ns/px |
| `souped-bw/22 - … Nico_2.tif` (the strip), level 3, 6 tiles, 1.12 Mpx | full | **34.8 / 29.8** (none coarser) | 33 ms | 17 / 6 ms; 18 / 8 ms | 63%; 56% | 84; 81 ns/px |
| | Levels only | **59.2 / 51.2** (none coarser) | 17 ms | 15 / 6 ms; 16 / 8 ms | 56%; 52% | 65; 66 ns/px |

- **No edit drawn with a part missing** in any run. Opening: `Lots.tif` 0.06 s, `BAD.tif` 0.88 to 0.89 s, the strip 0.10 to 0.11 s.
- **Stage build:** median 1.7 to 7.8 µs, longest 23 µs to 1.3 ms (the 1.3 ms once, `Lots.tif` Levels only with the PC profile).
- **Histogram stand-in:** 2.6 to 2.7 s (`Lots.tif`, full), 1.6 to 1.7 s (`BAD.tif`, full), 1.2 / 0.8 s (Levels only), 129 to 150 ms (the strip).
- **Against the target (15 a second on the laptop):** met for `BAD.tif` with the full tone (19.0) and for the strip (30 to 59); **missed** for `Lots.tif` (13.4 to 13.8 full, 9.8 Levels only) and for `BAD.tif` with Levels alone (14.2 to 14.4). Recorded, not relaxed. Against step 8 on the PC (4.8 / 5.0 full, 8.0 / 8.2 Levels only, 12 the strip), the full redraw with no tone fell from 96 to 160 ms to 11 to 20 ms; the tone stage now takes 78 to 93% of a colour redraw.
- **In the app:** "fast display: on"; `BAD.tif` open to sharp 1.06 s, tiles drawn 4, failed 0.
- **The one failing test** (`fast_display_gives_the_same_bits_on_every_system`, 693 passed, 1 failed, 4 ignored): the test's own input values came out differently on Windows, not the fast path (stage 2 handover, decision 63). Fixed in the test at `bb167a3`, `FAST_DISPLAY_BITS` unchanged; to be confirmed on the PC (handover, On the PC step 10: 694 passed, 0 failed, 4 ignored expected).

## Task 9 Step 4.6: softer only when needed (Mac)

### In plain English

On 17 November Ste chose "softer only when needed". While you drag, the picture stays sharp as long as each redraw keeps up (lands within two frames of the screen, 30 a second). Only when two redraws in a row can't does it switch to half detail, and it goes sharp again the moment you pause. On the Mac the long strip stays sharp all the way, as before, at the screen's own limit of 60 a second. The colour scans go to half detail after the first two redraws of a drag: with Levels alone they then reach 51 to 58 a second, past the target of 30; with several tools on, 18 and 25, still short of it. The target is not changed.

### What was run

As before (`redraw_bench`, 1920 × 1080 at fit, sRGB screen, histogram stand-in on), the seven runs of the handover's On the PC step 11 (`BAD.tif` with Levels alone twice), one at a time with nothing else heavy running, on the Mac (10 cores, 9 drawing tiles), 17 November, at `16b00a8`. The rule: `SLOW_REDRAW` 42 ms and two slow sharp redraws in a row (handover, decision 65).

### Edits drawn a second

| Scan | Tone | Edits drawn a second | Of them at the coarser level | Median edit to drawn: sharp (edits) / coarser |
|---|---|---|---|---|
| `35mm-colour/Lots.tif` | full | **17.8** | 87 of 89 | 200 ms (2) / 50 ms |
| | Levels only | **51.4** | 255 of 257 | 87 ms (2) / 16.7 ms |
| `120-colour/BAD.tif` | full | **25.2** | 124 of 126 | 150 ms (2) / 34 ms |
| | Levels only | **57.8**; **56.0** in a second run | 287 of 289; 278 of 280 | 70 ms (2); 69 ms (2) / 16.7 ms |
| the strip (`souped-bw/22 - … Nico_2.tif`) | full | **59.6** | **none** (0 of 298) | 16.7 ms (298) / – |
| | Levels only | **59.8** | **none** (0 of 299) | 16.7 ms (299) / – |

- **As expected:** the strip never went coarser, in either tone; the colour scans went coarser after the drag's first two redraws in every run, `BAD.tif` with Levels alone in both. No edit drawn with a part missing.
- **The two sharp edits** in each colour run are the drag's first two, the two slow ones in a row that turn it softer. Their median is of those two only, so it can't be compared with the sharp medians of the earlier runs, which were taken over whole drags.
- **Against step 4's figures** (the 150 ms rule, at `29c8172`: `Lots.tif` 19.0 / 14.0, `BAD.tif` 7.8 to 11.6 / 17.4, the strip 59.6 / 49.6 to 59.8, full tone / Levels alone): Levels alone now goes softer and is three to four times as fast; `BAD.tif` with the full tone was run once, and went softer after its first two redraws (124 of 126, 25.2 a second), where at 150 ms it went one way or the other from run to run (its sharp redraws, about 133 ms, are well over 42 ms, but one run is what was measured); `Lots.tif` with the full tone is about where it was (17.8 against 19.0). Levels alone is also above the 45 to 48 that coarser-first in every drag gave on 16 November; that was measured on top of `58e6213`, before step 4's review, so the two are not strictly comparable.
- **Single redraws** (not changed by the rule): full redraw toned / with no tone, `Lots.tif` 196 / 23 ms (full) and 78 / 20 ms (Levels only), `BAD.tif` 136 / 17 ms and 57 to 60 / 20 to 21 ms, the strip 27 / 18 ms and 25 / 18 ms.
- **Against the target (30 a second on the Mac):** met with Levels alone (51.4, 57.8, 56.0) and on the strip (59.6, 59.8); missed with the full tone (17.8 and 25.2, drawn softer). Recorded, not relaxed (handover, decision 64).

Commits: `16b00a8` (the rule and its tests), at which these figures were taken; then the review's fixes, `cd753f2` (another photo or version clears the softer state; more tests), which change nothing in a drag on one photo, so the figures stand.

## Task 10: the histogram (Mac)

### In plain English

The histogram is now worked out in the background each time the picture has finished redrawing, from the same picture size that fits the window. It takes about a second and a half for `Lots.tif` and one second for `BAD.tif` with several tools on, but it never holds the picture up: dragging is as fast as it was (17 and 26 updates a second with several tools, against 18 and 25 before, which is the usual run-to-run wobble). Nothing shows on screen yet; the Levels panel will draw it.

### What was run

`redraw_bench`, 1920 × 1080 at fit, sRGB screen, the full tone, with the real `Renderer::histogram` at the fit level in place of the stand-in (one at a time on its own thread, the newest request replacing a waiting one, as the worker does it). One run each, one at a time, nothing else heavy running, on the Mac (10 cores, 9 drawing tiles), 17 November, at `f73e26d`.

| Scan, fit view | Edits drawn a second | Of them coarser | Median edit to drawn: sharp (edits) / coarser | Histogram: made, each | Stage alone, one core |
|---|---|---|---|---|---|
| `35mm-colour/Lots.tif`, level 0, 15 tiles, 3.47 Mpx | **17.2** | 84 of 86 | 197 ms (2) / 51 ms | 4, **1507 ms** | 1215 ms (351 ns/px) |
| `120-colour/BAD.tif`, level 2, 12 tiles, 2.28 Mpx | **25.8** | 127 of 129 | 136 ms (2) / 34 ms | 5, **1026 ms** | 809 ms (354 ns/px) |

- **The drag:** 17.2 and 25.8 against 17.8 and 25.2 at `16b00a8` (Task 9 step 4.6), one run each, with a histogram running beside it in both. The bench asks for one after every edit drawn, more often than the app does (the app asks only when the document drawn is still the photo's), so these are on the cautious side. No edit drawn with a part missing.
- **A histogram** costs the tone stage over the fit level on one core and a little more: 1507 against 1215 ms, and 1026 against 809 ms; the counting, luma and clipping are the rest. On the laptop the stand-in took 1.2 to 2.7 s; the real one is to be timed there (handover, On the PC step 12).
- **Single redraws:** full redraw toned / with no tone, `Lots.tif` 193 / 21 ms, `BAD.tif` 144 / 19 ms; stage build median 2.7 and 1.8 µs.

## Task 11: a larger scan on the Mac (17 November)

Ste found some scans could be smoother during a drag in the new Levels panel, naming `souped-colour/S3 - 2 - Kodak 200 - Minolta - Whitefield - Bardedas_25.tif` (8-bit colour, 4547 × 3015, 44 MB). Measured once with `redraw_bench`, release build at the head of Task 11 (`c84118b`), nothing else running, sRGB screen, the histogram on, fit view level 1 of 5 (2274 × 1508, 15 tiles, 3.43 Mpx):

| Viewer | Tone | Edits drawn a second (target 30) | Of them coarser | Median edit to drawn: sharp (edits) / coarser | Histogram: made, each | Stage alone, one core |
|---|---|---|---|---|---|---|
| 1920 × 1080 | full | **18.2** | 89 of 91 | 185 ms (2) / 50 ms | 4, 1511 ms | 1212 ms (353 ns/px) |
| 1920 × 1080 | Levels alone | **36.8** | 182 of 184 | 69 ms (2) / 31 ms | 11, 484 ms | 366 ms (107 ns/px) |
| 2560 × 1350 (the Mac's own window) | full | **17.0** | 83 of 85 | 218 ms (2) / 51 ms | 3, 1625 ms | 1217 ms (355 ns/px) |
| 2560 × 1350 | Levels alone | **42.2** | 209 of 211 | 85 ms (2) / 18 ms | 11, 487 ms | 363 ms (106 ns/px) |

- With Levels alone, the only tool in the panel so far, the Mac is above the target of 30. With the full tone it is short, as `Lots.tif` is (17.8 at `16b00a8`): the tone stage is 88% of a full redraw.
- The bench has no GPU and no real window, so it cannot show everything felt on screen.
- **Decision (Ste, 17 November): go on to Task 12; the speed is recorded, not relaxed.** Faster tone sums (for example on the GPU) are to be put to Ste again once the colour and curves panels let him drag with several tools in the real window.

## Windows: softer only when needed, and the histogram (17 November, at `589ec99`)

### In plain English

On the laptop, with Levels alone, both colour scans now go to half detail during a drag and reach 28 to 33 updates a second, about twice the laptop's target of 15. The long strip stays sharp all the way, with Levels alone and with several tools on (42 and 57 a second). With several tools on, `BAD.tif` makes 18 a second, past the target, and `Lots.tif` 13.4, still short of it. A histogram takes 0.6 to 2.2 seconds on the laptop and never holds the picture up.

### What was run

The seven runs of the handover's On the PC step 11 (`BAD.tif` with Levels alone twice), which also give step 12's histogram lines: `redraw_bench`, release, 1920 × 1080 at fit, sRGB screen ("fast display on" in every run), the real histogram on. One at a time, nothing else running (the PC test watcher switched off first), on the PC (AMD Ryzen 5 5500U, 12 threads, 11 drawing tiles; 8 GB), 17 November, at the head `589ec99` (Task 12 and its reviews; the code of steps 11 and 12 is in it unchanged).

| Scan | Tone | Edits drawn a second (target 15) | Of them coarser | Median edit to drawn: sharp (edits) / coarser | Histogram: made, each | Full redraw toned / no tone | Stage alone, one core |
|---|---|---|---|---|---|---|---|
| `35mm-colour/Lots.tif` | full | **13.4** | 65 of 67 | 234 ms (2) / 67 ms | 3, **2225 ms** | 223 / 16.5 ms | 1939 ms (559 ns/px) |
| | Levels only | **28.4** | 140 of 142 | 100 ms (2) / 33 ms | 6, 907 ms | 87 / 16.3 ms | 691 ms (199 ns/px) |
| `120-colour/BAD.tif` | full | **18.4** | 90 of 92 | 167 ms (2) / 50 ms | 4, **1421 ms** | 144 / 11.1 ms | 1218 ms (533 ns/px) |
| | Levels only | **32.6**; **31.6** in a second run | 161 of 163; 156 of 158 | 67 ms (2); 67 ms (2) / 33 ms | 9, 573 ms; 9, 566 ms | 58 / 11 ms | 457 ms (200 ns/px) |
| the strip (`souped-bw/22 - … Nico_2.tif`) | full | **42.0** | **none** (0 of 210) | 17.0 ms (210) / – | 43, 117 ms | 16.0 / 6.4 ms | 98 ms (87 ns/px) |
| | Levels only | **56.8** | **none** (0 of 284) | 16.7 ms (284) / – | 47, 107 ms | 14.4 / 6.3 ms | 79 ms (70 ns/px) |

- **As the handover expected (step 11.3):** `Lots.tif` and `BAD.tif` with Levels alone nearly all coarser, in both `BAD.tif` runs, and at or above 15 (28.4, 32.6, 31.6). The strip with Levels alone: 0 coarser. The strip with the full tone, which the handover said might go softer on the laptop: it did not (0 of 210; its sharp redraw, 17 ms, is well under the 42 ms threshold). No edit drawn with a part missing in any run.
- **Against the target (15 a second on the laptop):** met everywhere except `Lots.tif` with the full tone, **13.4, missed**, the same figure as at `5647302` (Task 9 step 4, the 150 ms rule). It goes coarser after its first two edits, as on the Mac, but a coarser full-tone redraw of `Lots.tif` still takes about 67 ms on the laptop. Recorded, not relaxed.
- **The histogram (step 12.4):** 2.2 s (`Lots.tif`) and 1.4 s (`BAD.tif`) with the full tone; 0.9 and 0.6 s with Levels alone; about 0.1 s on the strip. The laptop's stand-in was 1.2 to 2.7 s, so it is in that range. The drag is where step 4 left it or faster.

## Windows: Task 12 by hand (17 November, at `589ec99`)

The handover's On the PC step 14.4, on the laptop, release build, Billy driving the window (details and figures in the handover, step 14's "Done on the PC"). All points pass. Measured along the way:

- **Eyedroppers on `Lots.tif`:** *Black* on the darkest spot gave black points red 19, green 17, blue 8; *White* on the brightest, red 246, blue 198. *Grey* on a cloud mid-tone took that spot from 199, 199, 146 to 197, 196, 197 on screen. On the grey strip, *Black* gave a master black of 43.
- **The clipping overlay** (pure red and pure blue counted over the picture at fit, every other pixel): Alt-dragging white to 180, 28,609 red; then black to 67, 38,926 red and 1,247 blue; *Clip* gives exactly the same counts. With the overlay off, the same edit shows 308 pure-red pixels of the photo's own (the rose).
- **Export with the overlay on** (8-bit TIFF, 2285 × 1517): no marks. 6,619 pure-red pixels, all inside the rose, 3 pure-blue; the corner that is solid red on screen averages 215, 245, 189.

## Windows: Levels against Photoshop (call C6) (17 November, at `fd357bc`)

### In plain English

The same Levels settings were put on the same photo by the editor and by Photoshop. The two pictures differ by about a hundredth of one step of brightness (out of 255) on average, and never by a whole step. So the editor's Levels does what Photoshop's does, including the order it applies the colour channels and the overall setting in.

### What was run

- A profile made for the check: ProPhoto RGB's primaries and white with the sRGB curve (made from the project's `prophoto.icc`, the three curves changed to ICC parametric type 3). A file in it holds exactly the perceptual values the editor's Levels works on, so Photoshop's Levels sees the same numbers.
- `Lots.tif` (2285 x 1517, 8-bit colour) exported by the engine (a scratch example built on `open_bench`, not committed) at original size, 16-bit, uncompressed, in that profile: once with no tone, once with Levels master 20 / 220 / gamma 0.80 / output 10 to 245, red 30 / 230 / gamma 1.40, blue gamma 0.70 (green untouched).
- Photoshop 2027, by script, opened the untouched export (profile kept, 16-bit) and applied the same numbers four ways: one Levels step with the master listed first, one with it listed last, two steps (colours then master), two steps (master then colours). Saved as 16-bit TIFF.
- Compared pixel by pixel, all three channels, in 8-bit steps.

### Results (difference from the editor's export, in 0-255 steps)

| Photoshop | Mean | 99% within | Worst |
|---|---|---|---|
| One Levels step (as its dialog), master listed first | 0.014 | 0.047 | 0.80 |
| One Levels step, master listed last | 0.014 | 0.047 | 0.80 |
| Colours, then master (two steps) | 0.015 | 0.051 | 0.81 |
| Master, then colours (two steps) | 5.555 | 13.32 | 27.84 |

The editor's export against the Levels formula applied to its own untouched export, colours first: mean 0.002, worst 0.01 (the 16-bit rounding). With the master first: mean 5.55, worst 27.8. Photoshop's single step, which is what its dialog does, matches colours first whichever way its list is ordered. Its small remaining difference is its own 15-bit working precision, largest where the gamma 1.40 curve is steepest.

## Windows: the redraw rate in the live window (17 November, at `fd357bc`)

The milestone check's reading with `--debug`, release build, window maximised (1920 x 1080), Levels alone, the grey handle swept back and forth without a pause (synthetic mouse, a move every 8 ms or more), the readout read from screenshots mid-drag:

| Scan | Edits drawn a second | Coarser | With a part missing | Window frames a second |
|---|---|---|---|---|
| `Lots.tif` | 28, 29 | 0 | 0 | 61 (longest gap 18 ms) |
| `BAD.tif` | 32, 39 | 0 | 0 | 61 (longest gap 18 to 19 ms) |

In line with the bench at the same commit (28.6 and 34.8 with Levels alone). With the pointer moved only every 30 ms, `Lots.tif` read 24 and 25: the mouse was the limit there.

## Task 20: the stage 2 checks, Mac (23 November, at `219358d`)

### In plain English

Everything passes on the Mac: all 1009 automatic tests, the check pictures (unchanged, to the last bit) and the 21 sample scans. Speed: dragging a tone slider is above the Mac's target of 30 updates a second with Levels alone (49 and 58) and on the long black-and-white strip (60), and short of it with five tools on at once on the colour scans (18 and 25, drawn slightly softer while you drag). That is where it was at Task 11; you chose then to record it, not lower the target, and to look at faster tone maths at the end of the stage. Opening and exporting are far inside their targets. The targets for opening, exporting, panning and memory are judged on the laptop (PC step 25).

### Step 1: the gates, golden and samples

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check licenses`: pass.
- `cargo test --workspace --no-fail-fast`: **1009 passed, 0 failed, 8 ignored**.
- `cargo test --release -p pe-engine --test golden --test samples`: golden **9 of 9** (the two tone files `golden_tone_colour` and `golden_tone_bw_toned` among them), samples **pass** (all 21, 72 s). `git diff --exit-code crates/pe-engine/tests/golden/`: no output, so the stage 1 golden files are unchanged.

### Step 3 on the Mac: the tone drag (`redraw_bench`)

As in Task 9 (1920 × 1080 at fit, sRGB screen, histogram on, master Levels gamma dragged 60 times a second for 5 s), 10 cores, one run each, nothing else heavy running. "Full" is balance, Levels, a master curve, saturation and vibrance. The bench has no split view; the split-view figures are read in the real window (below).

| Scan | Tone | Edits drawn a second (target 30) | Of them coarser | Median edit to drawn: sharp (edits) / coarser | Histogram: made, each |
|---|---|---|---|---|---|
| `120-colour/BAD.tif` | full | **25.4** | 125 of 127 | 133 ms (2) / 34 ms | 5, 1081 ms |
| | Levels alone | **57.8** | 287 of 289 | 54 ms (2) / 17 ms | 15, 345 ms |
| `35mm-colour/Lots.tif` | full | **18.0** | 88 of 90 | 217 ms (2) / 50 ms | 3, 1788 ms |
| | Levels alone | **49.0** | 243 of 245 | 70 ms (2) / 17 ms | 9, 556 ms |
| the strip (`souped-bw/22 - … Nico_2.tif`) | full | **59.6** | 0 of 298 | 17 ms (298) / – | 58, 87 ms |
| | Levels alone | **59.8** | 0 of 299 | 17 ms (299) / – | 82, 61 ms |

No edit was drawn with a part missing. Against Task 9's figures at `16b00a8` (17.8 / 51.4, 25.2 / 57.8, 59.6 / 59.8): the same within a run's spread, so Tasks 10 to 19 cost the drag nothing. **Against the target (30 on the Mac):** met with Levels alone and on the strip; missed with the full tone on the colour scans (18.0 and 25.4, drawn softer). Recorded, not relaxed (decision 64; Ste, 17 November); faster tone maths is for Ste's stage decision (step 6).

### Step 3 on the Mac: opening, export, memory (`open_bench`)

| | Target (on the laptop) | Mac |
|---|---|---|
| Open `Lots.tif` (35 mm 8-bit) to all levels | open to sharp < 2 s | 0.04 s, peak 19 MB |
| Open the synthetic 120 HDRi RAW (`make_hdri_raw`, 5400 × 6800) | open to sharp < 6 s | 0.07 s, peak 370 MB |
| Export a toned 120 frame, 16-bit LZW, original size: `BAD.tif` | < 30 s | 6.6, 6.0, 5.9 s (peak 313 to 320 MB) |
| The same, the synthetic 120 HDRi RAW | < 30 s | 5.8, 5.9, 5.9 s (peak 520 to 523 MB) |

In line with Task 9's 5.9 s for both. "Open to sharp", pan and zoom, and the peak with the histogram and split view showing are read in the real window with `--debug`, on the laptop (PC step 25).

### Step 3 on the Mac: the real window, with and without the split view (24 November, at `f4532e9`)

**In plain English.** In the editor itself, the split view costs nothing: every figure is the same with it on or off. With five tools on, `BAD.tif` draws 30 to 31 updates a second, just at the Mac's target of 30; `Lots.tif` draws 23 to 24, short of it, the same shortfall as in the bench, which Ste accepted for stage 2 (decision 164). The black-and-white strip draws 60 to 61. No update was drawn with a part missing, and the window kept up at 120 frames a second throughout.

Release build at `f4532e9` (no code change since `49d1acf`) with `--debug`, window filling the Mac's own screen (1728 × 1117 points, 3456 × 2234 pixels, 120 Hz; the external screen was not attached, so the photo area is smaller than in the earlier 1920 × 1080 reading), on copies of the scans in a scratch folder. Billy drove it with a synthetic mouse (macOS events); the readout was read from screenshots taken mid-drag. Each sweep: the Levels grey handle pressed and swept back and forth without a pause for 4 s, a move every 10 ms or so (96 to 101 moves a second, well above what the editor drew, so the editor, not the mouse, was the limit); readings at 1.6 s and 3 s. The tools were set by a saved setting made for the test and deleted after: on the colour scans balance (tint 8), Levels (the gamma swept), a master curve point (168 → 190), saturation 15 and vibrance 15, as on the PC; on the strip Levels and the same curve point.

| Scan | Split view | Edits drawn a second (two readings, target 30) | Coarser | A part missing | Window frames a second, longest gap |
|---|---|---|---|---|---|
| `Lots.tif` | off | **24, 23** | all | 0 | 120 to 121, 9 ms |
| | on | **24, 23** | all | 0 | 120 to 121, 9 ms |
| `BAD.tif` | off | **30, 31** | all | 0 | 120, 9 to 10 ms |
| | on | **30, 30** | all | 0 | 120 to 121, 9 ms |
| the strip | off | **61, 60** | 0 | 0 | 120, 9 ms |
| | on | **60, 60** | 0 | 0 | 120 to 121, 9 ms |

Open to sharp, as the readout showed: `Lots.tif` 2.38 s (the first opening, straight after start-up), `BAD.tif` 1.10 s, the strip 0.25 s.

**Against the target (30 on the Mac):** met on the strip and, just, on `BAD.tif`; missed on `Lots.tif` with five tools on (23 to 24), with and without the split view. Recorded, not relaxed (decision 64); it is the shortfall Ste accepted for stage 2 (decision 164), with faster tone maths as the fix when speed work is taken up. Against the milestone's reading with Levels alone (`Lots.tif` 28 and 29, `BAD.tif` 32 and 39), five tools cost `Lots.tif` about a fifth.

### Step 4 on the Mac: Curves against Photoshop (call C6) (24 November, at `b940067`)

**In plain English.** The same curves were put on the same photo by the editor and by Photoshop. The two pictures differ by about two hundredths of one step of brightness (out of 255) on average, and never by more than a twentieth of a step. That includes a steep curve that bends past its points, so the shape between the points is the same in both programs, not only the points themselves. Applied in the other order (the overall curve first, then the colours) they would be up to 10 steps apart, so the editor also applies Curves in Photoshop's order: each colour first, then the overall curve. With Levels already checked on the PC (decision 103), call C6 is confirmed for both tools.

**What was run.** `spikes/photoshop-curves` (kept in the repository so the numbers can be repeated; the milestone review asked for this):
- A profile made for the check, as for Levels: ProPhoto RGB's primaries and D50 white with the sRGB curve (ICC parametric type 3), made in code. A file in it holds exactly the perceptual values the editor's Curves works on, so Photoshop's Curves sees the same numbers.
- `Lots.tif` (2285 × 1517, 8-bit colour) exported by the engine at original size, 16-bit, uncompressed, in that profile: once with no tone, once for each case. Points as typed into Photoshop's Input and Output boxes (0 to 255):
  - **a**, colours and master together, with moved end points: master 0/0, 64/50, 180/205, 255/255; red 0/0, 128/150, 255/255; green untouched; blue 0/15, 120/110, 255/240.
  - **b**, a steep master curve whose spline overshoots (tests the shape between points and the clamp at 0 and 255): 0/0, 60/30, 128/200, 200/230, 255/255.
- Photoshop 2026 (Mac), by the script the spike writes, opened the untouched export (profile kept, 16-bit) and applied the same points: each case as one Curves step (what its dialog does); case a also as two steps each way round. Saved as 16-bit uncompressed TIFF.
- Compared pixel by pixel, all three channels (10,399,035 values), in 8-bit steps.

| Photoshop, against the editor's export | Mean | 99% within | Worst |
|---|---|---|---|
| a, one Curves step (as its dialog) | 0.018 | 0.03 | 0.04 |
| a, colours then master (two steps) | 0.018 | 0.04 | 0.04 |
| a, master then colours (two steps) | 3.725 | 10.03 | 10.05 |
| b, one Curves step | 0.007 | 0.03 | 0.04 |

The curves do change the picture: the untouched export against the editor's a is 19.8 on average (worst 45.3), against b 55.9 (worst 76.7). The remaining difference is within Photoshop's own 15-bit working precision. Decision 103 expected Photoshop's Curves spline to differ from the editor's natural spline; on these two cases, one with a curve that overshoots, it does not.

Still to do for step 4: the same on the PC (On the PC, step 26), and Ste's look by eye at 100 % on both machines.

## Task 20: the stage 2 checks, Windows (23 and 24 November, at `2f47fd4`)

### In plain English

Everything passes on the laptop: all 1001 automatic tests, the check pictures (unchanged) and the 21 sample scans. **In the editor itself every target is met:** dragging a tone slider with five tools on draws 28 to 41 updates a second on the colour scans, with or without the split view (target 15); scans open sharp in a quarter to just under a second (targets 2 and 6 seconds); panning and zooming run at 60 frames a second (target 30); and the editor peaked at 725 MB with the largest scan, the histogram and the split view showing (target under 2.5 GB). Exports take 9 to 12 seconds (target 30). The one miss is in the bench, which draws a bigger picture than the editor's window does: a 35 mm colour scan with five tools on, 13.6 a second against 15, as at Task 11. Ste, 24 November: keep the target at 15 and accept that shortfall for stage 2 knowingly (decision 164).

### Step 2: the gates, golden and samples

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check licenses`: pass.
- `cargo test --workspace --no-fail-fast`: **1001 passed, 0 failed, 4 ignored**, exactly as worked out. `cargo test -p pe-app --lib -- shortcuts panel_shortcuts`: 21 pass.
- `cargo test --release -p pe-engine --test golden --test samples`: golden **9 of 9** (`golden_tone_colour` and `golden_tone_bw_toned` within `golden.rs`'s tolerance), samples **pass** (all 21, 94 s). `identity_tone_leaves_every_stage_1_output_alone` passes (not ignored). `git diff --exit-code crates/pe-engine/tests/golden/`: no output.

### Step 3 on the laptop: the tone drag (`redraw_bench`)

1920 × 1080 at fit, sRGB screen, histogram on, master Levels gamma dragged 60 times a second for 5 s; 12 cores (11 drawing tiles), one run each.

| Scan | Tone | Edits drawn a second (target 15) | Of them coarser | Median edit to drawn: sharp (edits) / coarser | Histogram: made, each |
|---|---|---|---|---|---|
| `120-colour/BAD.tif` | full | **18.6** | 91 of 93 | 167 ms (2) / 50 ms | 4, 1493 ms |
| | Levels alone | **47.4** | 235 of 237 | 84 ms (2) / 17 ms | 8, 636 ms |
| `35mm-colour/Lots.tif` | full | **13.6** | 66 of 68 | 233 ms (2) / 67 ms | 2, 2507 ms |
| | Levels alone | **28.4** | 140 of 142 | 100 ms (2) / 33 ms | 6, 944 ms |
| the strip (`souped-bw/22 - … Nico_2.tif`) | full | **58.8** | 0 of 294 | 17 ms (294) / – | 33, 151 ms |
| | Levels alone | **59.8** | 0 of 299 | 17 ms (299) / – | 46, 109 ms |

No edit was drawn with a part missing. Against Task 11 on the laptop (Lots 13.4 full, BAD 18–19 full, Levels alone 28 to 33, the strip 42 to 59): the same or better, so Tasks 12 to 19 cost the drag nothing. **Against the target (15 on the laptop):** met everywhere but `Lots.tif` with the full tone, **13.6, missed**. Recorded, not relaxed (decision 64). Lots' fit view uses its full-size level (3.47 Mpx, more than `BAD.tif`'s 2.28), and the full tone stage costs about 450 ns a pixel on one core against about 170 with Levels alone.

### Step 3 on the laptop: opening, export, memory (`open_bench`)

| | Target | Laptop |
|---|---|---|
| Open `Lots.tif` to all levels | open to sharp < 2 s | 0.06 s, peak 19 MB |
| Open the synthetic 120 HDRi RAW (`make_hdri_raw`, 5400 × 6800, 318 MB, made in the scratch folder) | open to sharp < 6 s | 0.18 s, peak 372 MB |
| Export a toned 120 frame, 16-bit LZW, original size: `BAD.tif` | < 30 s | 11.5, 12.0, 12.0 s (peak 258 to 259 MB) |
| The same, the synthetic 120 HDRi RAW | < 30 s | 9.3, 9.2, 9.2 s (peak 467 to 469 MB) |

### Step 3 on the laptop: the real window (24 November)

Release build at `2f47fd4` with `--debug`, window maximised (1942 × 1102 pixels; the display is at 150 %), on copies of the scans in the scratch folder. Billy drove it from PowerShell (synthetic mouse and keys); the readout was read from screenshots taken mid-drag. Each sweep: the Levels grey handle pressed and swept back and forth without a pause for 4 s, a move every 8 ms or more (37 to 46 moves a second, so about 40 edits a second is the most the mouse could ask for); readings at 1.6 s and 3 s.

**(a) Open to sharp** (targets: 35 mm < 2 s, the largest 120 < 6 s)

| Scan | First opening after start-up | A later opening |
|---|---|---|
| `Lots.tif` | 0.27 s | 0.22, 0.25 s |
| the synthetic 120 HDRi RAW (5400 × 6800, 16-bit, 318 MB) | 0.44 s | 0.85 s (first opening in that session, after three other scans), 0.33 s |
| `BAD.tif` (for reference) | – | 1.05, 1.12 s |

**(b) The tone drag in the window** (target 15 a second). Colour scans: balance (tint 8), Levels (the gamma swept), a master curve point (168 → 190), saturation 15, vibrance 15. The strip: Levels and a master curve point (168 → 190).

| Scan | Split view | Edits drawn a second (two readings) | Coarser | A part missing | Window frames a second, longest gap |
|---|---|---|---|---|---|
| `BAD.tif` | off | **36, 38** | all | 0 | 60, 18 ms |
| | on | **41, 38** | all | 0 | 60, 19 ms |
| `Lots.tif` | off | **31, 33** | all | 0 | 60 to 61, 19 to 20 ms |
| | on | **29, 28** | all but one | 0 | 60 to 61, 20 to 33 ms |
| the strip | off | **42, 43** | 0 | 0 | 60, 18 to 19 ms |
| | on | **44, 43** | 0 | 0 | 60, 18 ms |
| the synthetic 120 (Levels alone, for the memory reading) | on | 32, 31 | 0 | 0 | 60, 19 ms |

Met everywhere, with or without the split view. The window's photo area (about 1530 × 780 pixels) is smaller than the bench's 1920 × 1080, so a redraw has fewer pixels to tone; that is why `Lots.tif` reads 28 to 33 here and 13.6 in the bench. The strip's figures, and probably the colour ones with the split view off, are near what the synthetic mouse asks for.

**(c) Pan and zoom on `BAD.tif` at 100 %** (target 30 frames a second). Space-drag back and forth across the photo for 4 s: **61, 61 frames a second, longest gap 19 to 20 ms**. Ctrl+= and Ctrl+- pressed alternately every 60 ms (three in, three out; then two and two) for 4 to 7 s: **60 to 61 frames a second, longest gap 18 to 19 ms**, in five readings of six; the sixth read 63 frames with one 192 ms gap, not seen again in four further readings (most likely Billy's own screenshot, taken 1.2 s before). Met.

**(d) Peak memory** (target < 2.5 GB). A fresh start on the synthetic 120 file, the histogram showing, split view on, the tone sweep above, then 100 % and a Space-drag pan for 4 s: **peak working set 725 MB** (`Get-Process` PeakWorkingSet64; photo buffers 367 MB). The session before, which opened `Lots.tif`, the synthetic 120, `BAD.tif` and the strip in turn with the split view and all the drags above, peaked at 748 MB. Met.

### Against the targets, Windows

| Target (on the laptop) | Result | |
|---|---|---|
| Tone drag ≥ 15 a second (bench) | 13.6 to 59.8 | **missed** for `Lots.tif` full tone (13.6); met elsewhere |
| Tone drag ≥ 15 a second (window, split view on and off) | 28 to 44 | met |
| Open to sharp: 35 mm < 2 s, largest < 6 s | 0.22 to 0.27 s; 0.33 to 0.85 s | met |
| Pan and zoom ≥ 30 frames a second | 60 to 61 | met |
| Toned 120 export < 30 s | 9.2 to 12.0 s | met |
| Peak memory < 2.5 GB | 725 MB (748 MB with four scans) | met |

The bench miss is recorded, not relaxed (decision 64). Ste's decision (24 November, decision 164): the target stays at 15, the shortfall is accepted for stage 2, and faster tone maths is the fix when speed work comes.

### Step 4 on the PC: Curves against Photoshop (call C6) (24 November, at `061197c`)

**In plain English.** The PC gives exactly the Mac's figures: the editor's Curves and Photoshop's are about two hundredths of a brightness step apart on average and never more than a twentieth of one, and the other order (overall curve first) is up to 10 steps away. So call C6 holds for Curves on both machines.

**What was run.** As on the Mac (above), with `spikes/photoshop-curves` built outside the workspace (`--target-dir target\spikes`), `export samples\35mm-colour\Lots.tif` into a scratch folder outside the repository, and Photoshop 2026 (Windows, 28.2.0) running the script it writes, driven by Billy through Photoshop's scripting interface (`DoJavaScriptFile`) rather than File → Scripts. One fix was needed first: on Windows the spike wrote the folder into the script as `//?/C:/...` (Windows' long-path form, from `canonicalize`), which Photoshop cannot open; it now drops that prefix.

| Photoshop, against the editor's export | Mean | 99% within | Worst |
|---|---|---|---|
| a, one Curves step (as its dialog) | 0.018 | 0.03 | 0.04 |
| a, colours then master (two steps) | 0.018 | 0.04 | 0.04 |
| a, master then colours (two steps) | 3.725 | 10.03 | 10.05 |
| b, one Curves step | 0.007 | 0.03 | 0.04 |

The untouched export against the editor's a: 19.841 on average (worst 45.30); against b: 55.901 (worst 76.66). Every figure matches the Mac's.

**By eye on the PC (Ste, 24 November): passes.** `base.tif` open in the editor (release build at `061197c`) and in Photoshop 2026 (Windows), with the same numbers in both, read back from each to confirm: Levels as decision 103 (master 20 / 0.80 / 220, output 10 to 245; red 30 / 1.40 / 230; blue gamma 0.70) and Curves case a (master 0/0, 64/50, 180/205, 255/255; red 0/0, 128/150, 255/255; blue 0/15, 120/110, 255/240), Levels below Curves in Photoshop's layers. Compared side by side at 100 %: the same. Seen along the way: the panel's scroll bar covers the curve's white end point (open items).

**By eye on the Mac (Ste, 25 November): passes.** The spike's `export` re-run on `Lots.tif` (release build at `3b64420`); two copies of its `base.tif`, one open in the editor and one in Photoshop 2026 (Mac). The same numbers as the PC's look: Levels as decision 103 and Curves case a. Billy set them: in the editor through a temporary saved setting picked from *Settings ▾ → Apply settings…* (since deleted), in Photoshop by script as two adjustment layers, Levels below Curves. Ste read them back in both programs and compared the two side by side at 100 %: the same ("a resounding pass").

Step 4 is done on both machines.

## Stage review, Mac (25 November, code at `bbcb435`)

- **Gates:** 1010 passed, 0 failed, 8 ignored, as worked out (1009 plus decision 166's test); fmt, clippy and licences pass. In release, golden 9 of 9 and samples pass; `git diff --exit-code crates/pe-engine/tests/golden/` no output. (PC with the same code: 1002/0/4, decision 166.)
- **Near-black round trip** (stage 1's IH-15 decision: run by hand at each stage review on each machine): `cargo test --release -p pe-color --test color measure_near_black_roundtrip -- --ignored --nocapture` at `0a773f0`, macOS aarch64. Every row is exactly the stage 1 table (`2026-11-11-stage-1-results.md`, Task 5 step 5): Adobe RGB with the others at 0, held channels up to 19 / 15 / 19; at 32768 the swept channel up to 6 / 7 / 4, thresholds 19 / 14 / 9; at 65535 up to 15 / 14 / 12, thresholds 120 / 63 / 29; sRGB, ProPhoto and Gray Gamma 2.2 all 0.


## Fixes from the Mac's stage 2 review (Mac, 25 November, at `231a3e6`)

- **Gates:** 1019 passed, 0 failed, 8 ignored (1010 plus nine tests: decisions 167 to 171); fmt, clippy and licences pass. In release, golden 9 of 9 and samples pass; `git diff --exit-code crates/pe-engine/tests/golden/` no output. PC expected 1010/0/4 (step 27).


## Stage review, PC (25 November, at `cb3c920`)

- **Gates:** fmt, clippy and licences pass. `cargo test --workspace`: **1010 passed, 0 failed, 4 ignored**, exactly as worked out, in the second and third full runs (the third on the code exactly as pulled). The first full run had one failure, `remembered_film::the_last_film_chosen_is_the_one_remembered`: timed out after 30 s waiting for the folder's memory to hold the last of four film choices (queue idle, no banner, no refusal). Not reproduced: 3 of 3 alone, 48 of 48 with 16 copies at once, and both later full runs. A failed folder-memory write is dropped without a retry by design (`worker.rs`, `RememberFolder`), which would give exactly this; renaming over a file while it is read was tested and is not the cause (2,000 of 2,000 renames succeeded). Cause not found, nothing changed (the PC's stage review, section 5, item 1).
- **Release:** golden 9 of 9, samples pass (21, 92 s); `git diff --exit-code crates/pe-engine/tests/golden/` no output.
- **Near-black round trip** at `cb3c920`, `platform: windows x86_64`: every row exactly the stage 1 table and the Mac's run above (Adobe RGB held channels up to 19 / 15 / 19 with the others at 0; at 32768 up to 6 / 7 / 4, thresholds 19 / 14 / 9; at 65535 up to 15 / 14 / 12, thresholds 120 / 63 / 29; sRGB, ProPhoto and Gray Gamma 2.2 all 0).


## Fixes from the independent acceptance review (Mac, 26 November, at `62ac0a0`)

- **The review's regressions, first run at `4e1b22f`:** S2-A2's pipe listing test and S2-A4's real-window test pass (fixed as B-1 and C-1); S2-A1's save test and S2-A3's Curves test fail as the review says.
- **Gates after the fixes (decisions 173 to 175):** 1029 passed, 0 failed, 9 ignored (1019 plus ten tests; the extra ignored is the review's pipe child helper); fmt, clippy and licences pass. In release, golden 9 of 9 and samples pass; `git diff --exit-code crates/pe-engine/tests/golden/` no output. PC expected 1016/0/4 (step 28).

## The outside reviewer's check of the fixes (26 November, at `09fddd9`)

- **Mac 9/10, up from 8:** S2-A1 to S2-A4 verified and closed for the Mac; no new blocker (`docs/Reviews/PhotoEditor-stage-2-acceptance-fixes-verification.md`).
- **The reviewer's own run** (macOS 26.5.1, Apple silicon, `cargo test --workspace --offline --locked`, with the 21 samples): 1029 passed, 0 failed, 9 ignored. The five golden files match the acceptance snapshot; the three from stage 1 match stage 1 byte for byte. The review's four regressions are byte-identical in the project.
- **Windows:** waits for PC step 28's actual results.

## PC step 28: the acceptance review's fixes on Windows (26 November, at `17c0022`)

- **Gates:** fmt and licences pass. Clippy `-D warnings` failed on Windows only (an unused `use super::*` in the review's `settings_presets/review_acceptance.rs`, used only by its Unix tests); fixed with `#[cfg(unix)]` on that line, no test changed, then passes. `cargo test --workspace`: **1016 passed, 0 failed, 4 ignored**, exactly as worked out, first full run. `remembered_film` passed.
- **S2-A1 on Windows:** `preset_temp_ownership` 2 passed, `settings` 35 passed (saves, name clashes, forced copies), `preset_pipe` 0 (Unix only). No sharing or access error: Windows moves the temporary file while the save holds it open.
- **Release:** golden 9 of 9, samples pass (21, 92.6 s); `git diff --exit-code crates/pe-engine/tests/golden/` no output.

## The loose ends (Mac, 26 November, code at `e7d1f28`, branch `stage-2-loose-ends`)

- **Gates:** fmt, clippy and licences pass. `cargo test --workspace`: **1075 passed, 0 failed, 9 ignored** (1029 plus 46 new tests; one more, Windows-only, makes 47). In release, golden 9 of 9 and samples pass; `git diff --exit-code crates/pe-engine/tests/golden/` no output. PC expected 1059/0/4 (step 29).
- Each batch had an in-house independent check (read only), and its findings were fixed before the next (decisions 176 to 187).

## PC step 29: the loose ends on Windows (26 November, at `9117d76`)

- **Gates:** fmt, clippy and licences pass, no Windows fix. `cargo test --workspace`: **1059 passed, 0 failed, 4 ignored**, exactly as worked out, first full run; `remembered_film` and the Windows-only held-file test pass. No sharing or access error.
- **The destination-link test on Windows:** soft link not made (no permission), export went through; hard link made, `DestinationChanged`, as on the Mac.
- **Release:** golden 9 of 9, samples pass (74 s); golden files unchanged.
- **Hand checks:** the overwrite line goes on the first key; a copied-in scan appears within 4.5 s; *Save as preset* saves in under 0.17 s (the greyed state too brief to see); the eyedropper after a turn at 22 % agrees with the screen across a two-tone edge (handover, step 29).

## Speed: where the time goes (PC, 26 November, at `b884572`; measurement only, nothing changed)

### In plain English

On the laptop, dragging a slider with five tools on redraws `Lots.tif` 13.6 times a second, against a target of 15. Two things make it slow. First, the tone work for each pixel does about 17 slow, very precise sums (powers, in 64-bit), and those take about two-thirds of the time; saturation and vibrance alone are half of it. (A second idea, that cores sat idle, turned out wrong: the editor already shares each square of the picture out in thin bands, and the laptop's 6 real cores are fully used.) Each edit while dragging takes 4 screen frames, sometimes 5; to reach 15 a second every edit has to fit in 4, so the work per pixel has to come down. Nothing has been changed; the choice is below, for you.

### What was run

`redraw_bench` as before (13.6 a second, the stage 92% of a full redraw: 217.5 ms toned, 18.1 ms with no tone; the stage alone 1568 ms on one core, 452 ns a pixel). Then a separate program in Billy's scratch folder, using the engine as it is: the same 15 level-0 working tiles of `Lots.tif` (3.47 Mpx), the bench's tone (balance 25 / −10; Levels master 0.05 / 0.92 / gamma 1.3, red gamma 0.9; master curve (0.25, 0.2), (0.75, 0.82); saturation 25, vibrance 15), `ToneStage::apply` on one core, best of 3.

### The tone stage, one core, ns a pixel

| Tone | ns a pixel |
|---|---|
| **The full tone** | **450.6** |
| full less saturation and vibrance | 236.2 (they cost **~215, 48%**) |
| full with both Levels gammas at 1 | 339.1 (the gammas cost **~112, 25%**) |
| full less vibrance | 387.1 (vibrance **~64**) |
| full less the curve | 420.6 (the curve **~30, 7%**) |
| full less balance | 451.0 (balance ~0) |
| balance alone (f32 path) | 3.9 |
| saturation alone (f32 path) | 205.3 |
| saturation and vibrance (f32 path) | 270.2 |
| Levels master, gamma 1 (exact path, no power) | 91.5 |
| Levels master, gamma 1.3 | 169.8 |
| Levels master 1.3 and red 0.9 | 202.4 |
| master curve alone (exact path) | 110.0 |

### The building blocks, one core

| Step | ns |
|---|---|
| `encode_f64` (the exact encode: one `powf`), a value | 16.97 |
| `Encoding::encode` (the table), a value | 4.19 |
| `decode_f64` (one `powf`), a value | 18.24 |
| `Encoding::decode` (the table), a value | 4.01 |
| A Levels step with a gamma (one f64 `powf`), a value | 16.74 |
| A Levels step, gamma 1, a value | 1.28 |
| The master curve's spline (4 points), a value | 6.22 |
| `SaturationPlan::apply`, saturation 25 and vibrance 15, a **pixel** | 236.44 |
| `SaturationPlan::apply`, saturation 25 alone, a **pixel** | 172.93 |

**Where the full tone's ~450 ns go:** about 17 f64 `powf` a pixel at ~17 ns each, about 290 ns, two-thirds: the exact encode 3 (~51 ns, 11%); Levels' gammas 4 (master on each channel, red's own; ~112 ns, 25%); saturation 7 (`decode_f64` ×3 for the linear pixel, `encode_f64` of `Y`, `decode_f64` ×3 of the moved channels; ~170 ns); vibrance's hue 3 (`encode_f64` of the sRGB channels; ~64 ns). Then the curve (~30 ns), and decodes by table, clamps and copying (~40 ns).

### Sharing the work between cores: already as fine as it helps (corrected the same day)

A first try split the bare tone stage over 11 threads by tile (5.9×, 267 ms) or by 64-row strip (8.0×, 197 ms), and suggested sharing the work in smaller pieces. **That was wrong for the real path:** `display_tile_and_path_with` already draws each tile in bands of 32 rows (`BAND_ROWS`) with `par_chunks_mut` on the tile pool, so free threads take bands of busy tiles. Measured on the real path (display tiles, the full tone, sRGB, an 11-thread pool, one task per tile as the worker does, working tiles cached, best of 7):

| View | Full tone | No tone |
|---|---|---|
| Level 0, the fit view, 15 tiles | **210.9 ms** (2123 ms of tile tasks open) | 14.1 ms |
| Level 1, the drag's coarser view, 6 tiles | **54.5 ms** (280 ms open) | 3.8 ms |
| One level-0 tile alone | 19.5 ms on 11 threads, 124.5 ms on one | |

The fit view's stage is 1558 ms on one thread, so the real path is about **8× faster on 11 threads**, the same as the strips. **The laptop (AMD Ryzen 5 5500U) has 6 physical cores, 12 logical**: 6 cores with two threads each give about 8× at best, so smaller pieces have nothing left to gain here. **The histogram doesn't hold the drag back either:** `redraw_bench --no-histogram` gives 13.8 and 13.6 a second, against 13.6 and 13.6 with it.

**Why 13.6 and not 15:** during the drag each edit takes a median **66.7 ms to be drawn, exactly 4 frames at 60 Hz**; the coarser redraw itself is ~55 ms of work, so each edit takes 4 frames, some 5, giving 13.6 a second. 15 a second needs every edit within 4 frames, so the work per pixel has to come down; how it is shared out can't do it.

### What this points to (not decided; for Ste)

- **Fewer exact powers** is the way. Saturation and vibrance are half the time: their decodes and encodes could use the `Encoding` tables, as `colour.rs` already says was for Task 7 to settle "against its accuracy rule". The exact encode before Levels is there on purpose (S2-B1-R1, black points), as are Levels' gammas; any change there needs the accuracy rules kept and checked by the tests. These change pixels within the rules, so screen and export change together.
- Balance and the curve are small; nothing to gain there.

## Speed: saturation and vibrance from the tables (PC, 26 November; decision 188)

### In plain English

Saturation and vibrance now use the editor's quick lookup tables instead of very precise sums. On the laptop, dragging a slider with five tools on `Lots.tif` now redraws **18.6 times a second (was 13.6), above the target of 15**; `BAD.tif` 28.4 (was 18.6). The picture changes by less than a 16-bit step: the check pictures still pass, the colour one now 1 step in 65,535 away from its saved file (2 allowed).

### Figures

| | Before | After |
|---|---|---|
| Tone stage, the bench's full tone, one core | 451 ns a pixel | **321** |
| Saturation and vibrance alone | 270 | 111 |
| Saturation alone | 205 | 82 |
| Display tiles, 11 threads, fit view (15 tiles) | 211 ms | 147 |
| Display tiles, 11 threads, the drag's coarser view (6 tiles) | 54.5 ms | 38.0 |
| `redraw_bench` `Lots.tif`, full tone | 13.6 a second (median edit 66.7 ms, 4 frames) | **18.6** (50.0 ms, 3 frames; three runs) |
| `redraw_bench` `BAD.tif`, full tone | 18.6 | **28.4** |
| Full redraw `Lots.tif` (bench) | 217.5 ms | 154.1 |

Accuracy: the table version against the exact plan, worst 9.5e-7 in linear; the stage against `reference_tone`, worst 6.0e-7 (was 4.8e-7); rule 8.6e-6. Golden 9 of 9 (`tone_colour.tif` largest difference 1, ±2 allowed), golden files unchanged; samples pass. The strip (grey; no saturation) reads 54 to 57 a second today on both the old and the new code (the laptop warm), against 58.8 earlier; its stage is unchanged at 74 ns a pixel.

### In the real window (PC, 26 November, at `9964c03`)

As step 3 on the laptop (24 November): release build with `--debug`, window maximised (1942 × 1102, display at 150 %), copies of that check's own `Lots.tif`, `BAD.tif` and `strip.tif` with their edits (balance tint 8, Levels, a master curve point 168 → 190, saturation 15, vibrance 15; the strip Levels and the curve point), the Levels grey handle swept back and forth for 4 s, readings at 1.6 s and 3 s, two sweeps each.

| Scan | Split view | Before (24 Nov) | Now | Coarser now | Mouse moves a second |
|---|---|---|---|---|---|
| `Lots.tif` | off | 31, 33 (all coarser) | **36, 37, 36, 39** | all | 41 to 43 |
| | on | 29, 28 (all but one) | **41, 38, 39, 39** | all | 40 to 41 |
| `BAD.tif` | off | 36, 38 (all coarser) | **25, 27, 30, 28** | **none** | 35 to 37 |
| | on | 41, 38 (all coarser) | **28, 29, 28, 29** | **none** | 29 to 32 |
| the strip (grey; no saturation) | off | 42, 43 | 55, 48, 49, 46 | none | 48 to 52 |
| | on | 44, 43 | 51, 44, 50, 46 | none | 49 |

Window 60 to 61 frames a second throughout, longest gap 18 ms (`BAD.tif` 20 to 26 ms); no edit with a part missing; open to sharp `Lots.tif` 0.50 s, `BAD.tif` 1.06 s, the strip 0.18 s. **`Lots.tif` is now near what the mouse asks for. `BAD.tif` now draws every edit sharp** (the redraw no longer takes the 150 ms that sends it to the coarser level), at 25 to 30 a second, where before it drew them all coarser at 36 to 41: sharper, and still well above 15. The strip's rise follows the mouse's (more moves a second this time); its tone has no saturation.

## Decision 188 on the Mac (27 November, at `6f8ae37`)

### In plain English

The PC's quicker saturation and vibrance sums pass every check on the Mac too. Dragging with five tools on `Lots.tif` is a little quicker, **18.8 a second (was 18.2)**, and `BAD.tif` **24.0 (was 22.4)**. The Mac's own target is 30, so it is still short there.

### Figures

| | Before (26 Nov, Mac) | After |
|---|---|---|
| Tone stage alone, `Lots.tif` fit view, one core | 355 ns a pixel | **262** |
| Tone stage alone, `BAD.tif` | | 273 |
| `redraw_bench` `Lots.tif`, full tone | 18.2 a second | **18.8** (coarser edits median 50.0 ms, 3 frames) |
| `redraw_bench` `BAD.tif`, full tone | 22.4 | **24.0** (coarser 33.6 ms) |
| Full redraw `Lots.tif` | | 162.4 ms (the stage 83%) |

Gates: fmt and clippy pass; **1080 passed, 0 failed, 9 ignored**; release golden 9 of 9 and samples pass, golden files unchanged. The Mac's coarser `Lots.tif` edit takes 3 frames at 60 Hz; 30 a second needs 2.

## Ste's two ideas and the panel names, by hand on the Mac (27 November, at `138fb90`)

Ste, on a copy of `Lots.tif`: titles light up with a hand pointer and still fold (decision 190); the Levels *Black* eyedropper on Master left Master's numbers alone and drew red, green and blue marks, matching the Red tab's handles; the Curves *Grey* eyedropper on the sky drew faint colour curves behind the master (decision 189); the panel names read Film Setup, Colour Balance, Saturation & Vibrance, Black & White (decisions 191 to 193). **All pass.**

## The tone stage in blocks of 64 pixels (Mac, 27 November; decision 194)

### In plain English

The editor now works through the picture 64 pixels at a time, one step at a time across the 64, so the Mac can overlap its slow sums instead of waiting on each one. Every pixel comes out exactly as before. Dragging a slider with five tools on `Lots.tif` now redraws **29 times a second (was 18.8)**, against the Mac's target of 30; `BAD.tif` **35 (was 24)**.

### Figures (Mac)

| | Before (decision 188) | After |
|---|---|---|
| Tone stage alone, `Lots.tif` | 262 ns a pixel | **171 to 173** |
| Tone stage alone, `BAD.tif` | 273 | **166 to 168** |
| `redraw_bench` `Lots.tif`, full tone | 18.8 a second | **29.0, 29.4, 29.4** (three runs) |
| `redraw_bench` `BAD.tif`, full tone | 24.0 | **35.2, 34.8** |
| Full redraw `Lots.tif` | 162.4 ms | 121.1 to 121.4 |
| Full redraw `BAD.tif` | 117.4 ms | 91.0 to 91.9 |

Gates at `1876293`: fmt and clippy pass; **1081 passed, 0 failed, 9 ignored**; release golden 9 of 9 and samples pass, golden files unchanged. Independent check: no Critical or Important finding; its two Minor test gaps (no 3-in 1-out case; the vibrance case not on the blocked path) fixed in `1876293`.

## S2-L1: export presets read without waiting (Mac, 27 November; decision 195)

The outside review of the loose ends (9/10, accept with conditions) found that a pipe named `.json` in the export presets folder made the preset list wait for ever. Its regression, `crates/pe-app/tests/review_stage2_loose_ends.rs`, added as given (formatted):

| | Before (`5e8ec2d`) | After |
|---|---|---|
| `review_stage2_loose_ends` | **1 failed**, 1 ignored (child killed after 3 s) | **1 passed**, 1 ignored |
| `exporting` | 31 passed | 31 passed |
| `cargo test --workspace` | 1081 / 0 / 9 | **1082 / 0 / 10** |

Adding up the `test result` lines gives 1083 passed: the review's child helper prints its own "1 passed" line, which counts it twice. The tests are 1082 passed, 10 ignored (without the new file: 1081 / 0 / 9, the same way). fmt, clippy and licences pass. Nothing drawn or exported changes (no engine change), so the release golden and samples run was not repeated. Windows: the new test file is Unix-only, so step 30 still expects 1065/0/4.

## PC step 30 (27 November, at `1f5a407`)

### In plain English

On the laptop, on the version with the export-preset fix: every check passes (1065 tests, as worked out), and the check pictures are unchanged. The 64-at-a-time change makes the tone sums about a fifth quicker here (a third on the Mac), but dragging is the same as before, **18.6 a second on `Lots.tif` and 28.4 on `BAD.tif`**: each `Lots.tif` change still takes 3 screen frames, and getting to 2 needs the coarser redraw under about 33 ms.

### Checks

`1f5a407` is the head with decision 195 (it adds only a design note after `f2bec19`). fmt, clippy (`-D warnings`) and licences pass. `cargo test --workspace`: **1065 passed, 0 failed, 4 ignored**, first run, exactly as worked out (step 29's 1059, five from decisions 188 to 190, and `blocked_run_is_the_per_pixel_loop_bit_for_bit`; `review_stage2_loose_ends.rs` is Unix-only and compiles to no test here). Release golden 9 of 9, samples 1 of 1 (83.8 s); `git diff --exit-code crates/pe-engine/tests/golden/` no output.

### Speed (`redraw_bench`, full tone, three runs each)

| | Decision 188 (26 Nov) | Now |
|---|---|---|
| Tone stage alone, `Lots.tif`, one core | 321 ns a pixel | **257 to 259** |
| Tone stage alone, `BAD.tif` | | 253 to 256 |
| `redraw_bench` `Lots.tif` | 18.6 a second (coarser 50.0 ms, 3 frames) | **18.6, 18.6, 18.8** (coarser 50.0 ms, 3 frames) |
| `redraw_bench` `BAD.tif` | 28.4 | **28.2, 28.2, 28.4** (coarser 33.3 ms, 2 frames) |
| Full redraw `Lots.tif` | 154.1 ms | 138.6 to 140.0 (the stage 87%) |
| Full redraw `BAD.tif` | | 92.1 to 93.6 (the stage 85%) |

No hand check (the panel names were Ste's on the Mac; decision 194 changes no pixel).

## The stage's own power, eight side by side (PC, 27 November; decision 196)

Branch `stage-2-faster-powers`, at `8474097`; not merged into `stage-2-tone-colour`.

### In plain English

The editor used to ask Windows (or macOS) for each "power" sum, about seven times a pixel. It now does them itself, eight at a time, so the processor can work on several at once. Dragging a slider with five tools on `Lots.tif` now redraws **26 to 27 times a second on the laptop (was 18.6)**: each change shows in 2 screen frames instead of 3. `BAD.tif` was already at 2 frames and stays at 28.5. The histogram is quicker too. The answers are within a few parts in ten million billion of the system's, the check pictures come out as before, and the Mac and the PC now give exactly the same answers.

### Where the time went (scratch `stagebench`: the stage alone, one core, synthetic pixels, runs interleaved)

The first runs were thrown away: the laptop had gone onto battery and was running at half speed (everything, the no-tone redraw too, took twice as long). On mains power two repeated runs agreed within 1%:

| Part of the full tone | ns a pixel |
|---|---|
| All of it | 314 |
| The encode's three powers | 68 |
| Levels' four gamma powers | 70 |
| Saturation and vibrance | 144 (vibrance 71) |
| Curves | 26 |

A cheaper hue remainder (`rem_euclid`) made no difference and was dropped.

### What was tried

| Version | Full tone, ns a pixel |
|---|---|
| The system's `powf` | 314 |
| Our power, one at a time (Horner) | 566 |
| Our power, one at a time (Estrin) | 448 |
| Our power, eight side by side | **270** |

One at a time ours is slower than `powf`: each of its ~25 steps waits on the one before. Eight side by side, the steps overlap.

### Figures (`redraw_bench`, full tone, three runs each)

| | Before (step 30) | After |
|---|---|---|
| `Lots.tif` drag | 18.6, 18.6, 18.8 a second (coarser 50.0 ms, 3 frames) | **26.8, 26.0, 27.0** (coarser 33.4 ms, 2 frames) |
| `BAD.tif` drag | 28.2, 28.2, 28.4 | 28.6, 28.4, 28.4 |
| Tone stage alone, `Lots.tif` | 257 to 259 ns a pixel | **190 to 192** |
| Tone stage alone, `BAD.tif` | 253 to 256 | 187 to 189 |
| Full redraw `Lots.tif` | 138.6 to 140.0 ms | 115.1 to 115.6 |
| Full redraw `BAD.tif` | 92.1 to 93.6 ms | 76.0 to 76.6 |
| Histogram `Lots.tif` | 1842 to 1875 ms | 1623 to 1635 |
| Histogram `BAD.tif` | 1164 to 1226 ms | 869 to 874 |

Without the histogram's blocked path, `Lots.tif` drags at 27.6 to 28.0 but the histogram takes 2150 ms (slower than before); kept with it. Forcing the side-by-side power inline made the blocks slower (107 to 114 ns on the bench), so only the one-at-a-time pieces are forced.

### Accuracy

Against the PC's `powf`: the encode's power within 2 f64 steps, the decode's within 4, Levels' gamma within 9 (every gamma from 0.10 to 9.99); the tests allow 4, 6 and 11. A result within 0..=1 is under 4e-16 of `powf`'s. Stage against `reference_tone` worst 6.0e-7 (as before; rule 8.6e-6); Levels and Curves against the reference 5.7e-10; the f64 round trip 1.8e-15 (rule 1e-12). Golden 9 of 9 (`tone_colour.tif` largest difference 1, as before), golden files unchanged; samples 1 of 1.

### Checks

fmt, clippy (`-D warnings`) and licences pass. `cargo test --workspace`: **1072 passed, 0 failed, 4 ignored** (step 30's 1065 plus seven). Mac: step 31.


## Step 31: the faster powers on the Mac (28 November)

Branch `stage-2-faster-powers`, at `5b0886c` (code `8474097`). MacBook on battery (98%) throughout; the version before, run on battery the same way, gave decision 194's figures (`Lots.tif` 28.8 against 29.0 to 29.4, `BAD.tif` 35.0 to 35.4 against 34.8 to 35.2), so the battery did not skew the comparison.

### In plain English

Everything passes on the Mac, and the pictures are the same as before. **But the Mac draws no faster:** macOS's own power sums were already about as quick as the editor's eight at a time, so dragging on `Lots.tif` stays at about 29 changes a second and on `BAD.tif` about 35. The Mac's sums alone are 2 to 4% slower, too little to show in the drag. **The histogram is a quarter quicker** (`Lots.tif` about 1.1 s instead of 1.45 s, `BAD.tif` 0.68 s instead of 0.9 s). (By design, decision 196, the Mac and the PC now get exactly the same answers for these sums; no test here compares the two machines' bits.) The speed-up is the laptop's (18.6 to 26 to 27 a second).

### Checks

fmt, clippy (`-D warnings`) and licences pass. `cargo test --workspace`: **1089 passed, 0 failed, 10 ignored**, as worked out (adding up the `test result` lines gives 1090: one child helper prints its own line, as at `66c2a61`). The accuracy tests against macOS's `powf` print the same worst as the PC's: the encode 2 steps, the decode 4, Levels' gamma 9 (allowed 4, 6 and 11). Release golden 9 of 9 (`tone_colour.tif` largest difference 1, the rest 0; the identity test passes), samples 1 of 1, golden files unchanged.

### Speed (`redraw_bench`, full tone)

First, three runs each of the new version: `Lots.tif` 28.8, 28.2, 28.6 a second (coarser 33.2 ms), the stage alone 173 ns a pixel, full redraw 120 to 123 ms, histogram 939 to 950 ms; `BAD.tif` 47.4, 45.0, 44.8 (coarser 16.7 ms), the stage alone 167, full redraw 89 to 90 ms, histogram 592 to 594 ms. The `BAD.tif` drag was above decision 194's 35 while the stage alone was the same, so Billy built the version before (`stage-2-tone-colour`, `e71fe9e`) and ran the two in turn, old then new, two rounds, same conditions:

| | Before (`e71fe9e`) | After (`5b0886c`) |
|---|---|---|
| `Lots.tif` drag | 28.8, 28.8 a second (coarser 33.3 to 33.4 ms) | 28.8, 28.8 (coarser 33.2 to 33.4 ms) |
| `BAD.tif` drag | 35.0, 35.4 (coarser 28.2 to 28.9 ms) | 36.2, 33.8 (coarser 28.0 to 31.2 ms) |
| Tone stage alone, `Lots.tif` | 176 to 177 ns a pixel | 180 to 181 |
| Tone stage alone, `BAD.tif` | 167 to 170 | 173 to 174 |
| Full redraw `Lots.tif` | 119.6 to 120.4 ms | 118.7 to 118.8 |
| Full redraw `BAD.tif` | 85.9 to 86.6 ms | 84.9 to 85.4 |
| Histogram `Lots.tif` | 1440 to 1490 ms | **1107 to 1118** |
| Histogram `BAD.tif` | 879 to 917 ms | **671 to 683** |

So on the Mac the drag is unchanged (within run-to-run noise), the stage alone 2 to 4% slower, the histogram 22 to 27% quicker. The 45 to 47 `BAD.tif` drags of the first runs did not come back in the side-by-side runs, for either version; they are put down to the machine's state at the time (the same build gave 33.8 to 36.2 a few minutes later), not to the change. No hand check (step 31 asks for none).

## The Google Drive round trip, the Mac's half (28 November)

At `d8cbd19` (release build rebuilt on the Mac). The folder came back by the Drive website (download, unzipped to the Mac Desktop at 11:01; the files' times are the zip's, 28 November 02:59 to 03:00). The three scans are byte-identical to `Lots.tif`, `…HP5_11.tif` and `OK_WITH_NEWTON.tif` (SHA-256). Before opening, the edits files held the PC's state: `120 black and white.tif` Levels gamma **1.50**, `save_count` 132, the master curve point and highlight toning at 100 kept; the 35mm and 120 colour edits as before. **Ste opened all three: Levels showed 1.50, no "this scan has changed", no read-only notice, on any of them.** After: in each edits file only `scan_modified_ms` (now the Mac copy's time) and `save_count` (+1) changed; each new `.bak` is the file as it came from the PC, field for field; no temporary file left; the scans not written. The same as the PC's half. **The Drive round trip passes both ways.**

## Decision 196 taken out: S2-FIN1 (Mac, 28 November; decision 197)

At `6435003`. The code under `crates/` is `e71fe9e`'s, plus the reviewer's `review_stage2_final_precision.rs`.

### In plain English

The outside reviewer found that the faster sums could, in one rare setup, turn a pixel that should be black slightly red. Ste chose to take them out. The picture code is back to what the reviewer had passed, the reviewer's two tests pass, and every other check passes. Speed is as before the faster sums: the laptop 18.6 a second on `Lots.tif` (target 15), the Mac about 29.

### Checks

The reviewer's two tests on `a532c53` first: **2 failed** (release), as the review says. After the change: **2 passed**, normal and release. fmt, clippy (`-D warnings`) and licences pass. `cargo test --workspace`: **1084 passed, 0 failed, 10 ignored** (raw sum 1085, the child helper as before). Release golden 9 of 9 (`tone_colour.tif` largest difference 1, the rest 0), samples pass, golden files unchanged.

### Speed (`redraw_bench`, full tone, one run each, battery)

| | `Lots.tif` | `BAD.tif` |
|---|---|---|
| Drag | 28.6 a second (coarser 33.3 ms) | 38.6 (coarser 20.7 ms) |
| Full redraw | 120.1 ms | 90.2 ms |
| Stage alone | 203 ns a pixel | 195 |
| Histogram | 1345 ms | 805 ms |

The same code as the "before" column of step 31's side-by-side (`Lots.tif` 28.8, `BAD.tif` 35.0 to 35.4, the stage alone 176 to 177 and 167 to 170). The drag and the full redraw agree; the stage alone read higher in this run, which with unchanged code is put down to the machine's state. PC: step 32.

## PC step 32 (28 November, at `b9cf469`; decision 197)

The code under `crates/` is `6435003`'s: `e71fe9e`'s (step 30's) plus the reviewer's `review_stage2_final_precision.rs`. Mains power (checked: `PowerOnline` true, 100%).

### In plain English

On the laptop, with the faster sums taken out: every check passes (1067 tests, as worked out), the reviewer's two new tests pass, the check pictures are unchanged, and the speed is back where it was in step 30: **18.8 a second on `Lots.tif` and 28.2 on `BAD.tif`** (target 15).

### Checks

fmt, clippy (`-D warnings`) and licences pass. `cargo test --workspace --no-fail-fast`: **1067 passed, 0 failed, 4 ignored**, exactly as worked out (step 30's 1065 and the reviewer's two). The first run (without `--no-fail-fast`) stopped on one failure: `pe-app --test persistence`, `a_second_discard_after_a_late_save_changes_nothing` (stage 1, IH-4), `assertion failed: !w.state().dirty()` at line 1600. Its code and the code it tests are unchanged since step 30, where it passed; `cargo test -p pe-app --test persistence` then passed **20 runs of 20** (72 passed, 1 ignored each), and the full rerun passed. Taken as a one-off timing failure; if it recurs, it is worth a look. `cargo test --release -p pe-engine --test review_stage2_final_precision`: **2 passed** (`a_channel_power_does_not_cross_the_master_black_point`, `a_real_pixel_stays_black_through_render_histogram_and_sampling`). Release golden 9 of 9, samples 1 of 1 (63.5 s); `git diff --exit-code crates/pe-engine/tests/golden/` no output.

### Speed (`redraw_bench`, full tone, one run each)

| | Step 30 (`1f5a407`) | Decision 196 (`8474097`) | Now |
|---|---|---|---|
| `Lots.tif` drag | 18.6 to 18.8 a second | 26.0 to 27.0 | **18.8** (coarser 50.0 ms, 3 frames) |
| `Lots.tif` full redraw | 138.6 to 140.0 ms | 115 | 142.6 (the stage 87%) |
| `Lots.tif` stage alone | 257 to 259 ns a pixel | 191 | 254 |
| `Lots.tif` histogram | 1842 ms | 1627 | 1870 |
| `BAD.tif` drag | 28.2 to 28.4 | 28.4 to 28.6 | **28.2** (coarser 33.3 ms, 2 frames) |
| `BAD.tif` full redraw | 92.1 to 93.6 ms | | 93.5 (the stage 85%) |
| `BAD.tif` stage alone | 253 to 256 ns | 188 | 251 |
| `BAD.tif` histogram | 1226 ms | 871 | 1224 |

Back to step 30's figures, as expected. No hand check.
