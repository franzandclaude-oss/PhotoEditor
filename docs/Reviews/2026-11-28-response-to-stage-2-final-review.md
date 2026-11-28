# Response to the stage 2 final review

**Date:** 28 November 2026
**Review answered:** `PhotoEditor-stage-2-final-review.md` (snapshot `a2d3389`, code `a532c53`): 9/10, **hold this revision's merge on S2-FIN1 (P2)**. S2-L1, the final Mac/PC records, the Drive return leg and the incomplete-copy case closed or accepted; the earlier settled items stay settled.
**Fixed on:** `stage-2-tone-colour`, `6435003` (handover, decision 197).

## Dispositions

| ID | What changed | Tests |
|---|---|---|
| **S2-FIN1** P2 | **Accepted; repaired by your option 1: decision 196 is taken out of stage 2** (Ste, 28 November). Everything under `crates/` is again exactly as at `e71fe9e` (`git diff e71fe9e 6435003 -- crates` shows only the added test file): `tone/power.rs` is gone, and `encode_f64`, `decode_f64`, `levels_f64`, `LevelsPlan` (scalar and lanes) and the histogram's path are back on the system's `powf` and decision 194's blocks of 64. So every caller you named (`LevelsPlan::apply`, `apply_lanes`, the public helper) is covered, not only the scalar helper. The references, the near-black tests (S2-B1-R1) and the tolerances are unchanged. The candidate fallback patch was not used: with 196 out it has nothing to patch, and it would have needed its own speed and Windows runs. | Your `review_stage2_final_precision.rs`, added as given. Confirmed first on `a532c53`: **2 failed** (release). After: **2 passed**, in both the normal and release profiles. |

## Checks (Mac, at `6435003`)

- fmt, clippy (`-D warnings`) and licences pass.
- `cargo test --workspace`: **1084 passed, 0 failed, 10 ignored** (1082 at `66c2a61` plus your two; the raw sum of `test result` lines is 1085, the child helper as before).
- Release golden 9 of 9 (`tone_colour.tif` largest difference 1, as before 196), samples pass, `git diff --exit-code crates/pe-engine/tests/golden/` no change.
- Speed, one run each, on battery: `Lots.tif` 28.6 a second (coarser 33.3 ms), `BAD.tif` 38.6 (coarser 20.7 ms); full redraw 120 and 90 ms; histogram 1345 and 805 ms. The same code as the "before" column of the step 31 side-by-side (`Lots.tif` 28.8, `BAD.tif` 35.0 to 35.4), within its run-to-run spread. The stage alone read 203 and 195 ns a pixel in this run against 176 and 167 to 170 earlier the same morning on the same code; the drag and full redraw did not move, so this is put down to the machine's state, not the code.
- **Windows:** PC step 32 on this revision (expected **1067 passed, 0 failed, 4 ignored**: step 30's 1065 plus your two, which run on both systems), release golden and samples, and one speed run each to confirm step 30's figures (`Lots.tif` 18.6, `BAD.tif` 28.4). To follow.

## What this means for speed

The figures in force are those before decision 196: the laptop 18.6 a second on `Lots.tif` (target 15, met), `BAD.tif` 28.4; the Mac about 29 on `Lots.tif` (0.6 short of 30, decision 164's accepted exception) and 35 on `BAD.tif`. The 196 figures (laptop 26 to 27) no longer apply to stage 2. A faster power that holds the composed Levels error contract can be tried again in a later stage, with composed boundary cases like yours from the start.

## Next

PC step 32 at this revision; then these results back to you for the merge decision on that one pinned revision.
