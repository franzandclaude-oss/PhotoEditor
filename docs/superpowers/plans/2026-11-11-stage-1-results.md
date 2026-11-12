# Stage 1: measured results

Numbers the stage 1 plan (`2026-11-11-stage-1-foundation.md`) asks to be measured rather than assumed. Each section names the task and step it belongs to.

## Task 5, step 5: near-black round trip through the working space *(M3)*

### In plain English

When a photo's numbers are converted into the app's internal colour space and straight back again, they should come back unchanged. For three of the four profiles tested (sRGB, ProPhoto, Gray Gamma 2.2) they do, exactly, for every possible value. For Adobe RGB, a colour channel that is almost pure black can come back very slightly different (at most 19 parts in 65,535) when the other channels of the same pixel are bright. That is far too small to see. Everything that is not almost black comes back within one part in 65,535.

These figures are from the Mac only. **Windows: not yet measured.**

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

**Windows: not yet measured.** Run the same command on the Windows laptop and add its table here.

### Constants committed

`crates/pe-color/src/precision.rs`, each the macOS figure rounded up to the next power of two:

- `NEAR_BLACK_THRESHOLD_U16 = 128` (measured 120)
- `NEAR_BLACK_MAX_ERROR_U16 = 32` (measured 19)

The plan asks for the larger of the two platforms' figures. These are provisional until the Windows run: if Windows gives a larger rounded figure, the constants go up to match.

## Task 6b: real-sample smoke test and load times

### In plain English

Every one of the 21 sample scans opens and loads in full, each is the kind of file the plan expected (with one correction to the plan's table, below), and none of them is altered by being opened: each file was checked byte for byte before and after.

On the Mac, loading is fast. The slowest sample (the compressed 120 colour scan `BAD.tif`) takes about 0.7 seconds; the uncompressed ones, including the HDRi RAW and the very wide strip, take a few hundredths of a second. The memory used is almost exactly the size of the picture's own buffers: nothing large is held on the side.

These figures are from the Mac only, which is much faster than the Windows laptop the targets are set for. **Windows: not yet measured.** The targets (35mm 8-bit under 2 s, 120 HDRi RAW under 6 s) are judged on the laptop.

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

**Windows: not yet measured.** Run both commands above on the Windows laptop and add its table here. `open_bench` reports the peak working set there.
