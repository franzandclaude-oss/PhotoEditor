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
