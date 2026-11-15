# Stage 2: measured results

Started 15 November 2026 with Task 9. Each section has a plain-English part first.

## Task 9: redraw speed on the real drag path

### In plain English

A slider will send about 60 changes a second. Billy's test drive makes exactly those changes, on the app's real drawing path, and counts how many reach the screen each second. The target is at least 30 a second on the Mac and 15 on the laptop, at the whole-photo view. On the Mac it is 6.4 a second for the colour scans with several tools on, 10 to 12 with Levels alone, and 20 for the long black-and-white strip: the Mac misses its target. The target is not changed; the laptop's figures come next, and then the way to speed it up is chosen.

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

### Windows

Not yet run (handover, On the PC, step 8).
