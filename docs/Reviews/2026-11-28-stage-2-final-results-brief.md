# PhotoEditor: stage 2 final results for the merge decision (brief)

**Snapshot:** `PhotoEditor-stage-2-final.zip`. The archive comment gives the commit on branch `stage-2-tone-colour`. **The code is as at `a532c53`**, the same code as `8474097` (decision 196) on top of the S2-L1 fix. The commits after `a532c53` add documents only (the Mac's step 31, the Drive return leg, the PC's pull note and this brief).

**Previous round:** `PhotoEditor-stage-2-loose-ends-review.md` (snapshot `5e8ec2d`, code `1876293`): 9/10, **accept with conditions**. S2-A1 to S2-A4 closed across platforms; the carried items settled. You asked for three things before the merge decision: (1) repair S2-L1; (2) PC step 30 on the final repair revision; (3) the Drive return leg on the Mac, and a record of the incomplete-copy behaviour. Our answer: `docs/Reviews/2026-11-27-response-to-stage-2-loose-ends-review.md`.

**You asked for one pinned revision.** Since your review, one code change has gone in: **decision 196, the tone stage's own power function** (Ste asked to try it after step 30, then chose to put it in stage 2). So the final results below are on the code at `a532c53`, both systems, and step 30 (on the code before decision 196) is kept only as the "before" figures.

## What this round is for

1. **Confirm the three conditions are met** (below).
2. **Review decision 196**, the only code you have not seen: 7 files, about 500 lines added, in `crates/pe-engine/src/tone/`. It changes output by tiny amounts, so **please check that it stays inside the design's accuracy rule and the one-path rule** (screen and export share one path).
3. **Your decision on the merge into `main`.**

## The three conditions

### 1. S2-L1: export preset blocked on a pipe named `.json`

Fixed as you proposed (decision 195, `66c2a61`): `read_preset` (`crates/pe-app/src/export/presets.rs`) opens with `pe_engine::open_without_waiting`, refuses anything that is not an ordinary file *by the opened handle*, then reads under the 64 KB cap. Your regression test `review_stage2_loose_ends.rs` is in the repository: it failed before the fix (child killed after 3 s) and passes after. It is Unix-only (Windows has no FIFO in the folder). Details: our response, S2-L1; handover, decision 195.

### 2. The final run on both systems, on the pinned code

| | Windows (PC) | macOS (Mac) |
|---|---|---|
| Revision | `8474097` (code identical to `a532c53`) | `5b0886c` (code identical to `a532c53`) |
| fmt, clippy `-D warnings`, `cargo deny check licenses` | pass | pass |
| `cargo test --workspace` | **1072 passed, 0 failed, 4 ignored** | **1089 passed, 0 failed, 10 ignored** |
| Release golden | 9 of 9 | 9 of 9 (identity test passes) |
| Release samples | pass | pass |
| `git diff --exit-code crates/pe-engine/tests/golden/` | no change | no change |
| Power accuracy against the system's `powf` (worst, f64 steps) | encode 2, decode 4, Levels 9 | encode 2, decode 4, Levels 9 |

(The Mac's raw sum of `test result` lines is 1090: one child-process helper prints its own line, as at `66c2a61`.) `git diff 5b0886c a532c53 -- crates Cargo.lock` and `git diff 8474097 a532c53 -- crates Cargo.lock` are both empty. The PC pulled the merged head at `1a8ffe0` (note `a2153b4`); nothing to rerun.

For the record, **PC step 30** on the code before decision 196 (`1f5a407`, with S2-L1 fixed): 1065/0/4, golden 9 of 9, samples pass, golden files unchanged.

### 3. The Google Drive round trip

- **PC half (26 November):** passed. Handover, Open items, Drive item.
- **Mac return leg (28 November, release build at `d8cbd19`):** passed. The three scans came back byte-identical (SHA-256) to the originals. Before opening, `120 black and white.tif`'s edits file held the PC's **Levels gamma 1.50**, `save_count` 132, its curve point and highlight toning kept; the other two scans' edits as before. Ste opened all three: 1.50 shown, **no "this scan has changed", no read-only notice**. After: only `scan_modified_ms` and `save_count` (+1) changed in each edits file; each new `.bak` equals the file as it came from the PC, field for field; no temporary file left; the scans not written. Results file, "The Google Drive round trip, the Mac's half".
- **Incomplete copy: not applicable, and we ask you to accept that.** Ste moves folders with the Google Drive *website* (download and upload), not the Drive app; there is no Drive client on the Mac. The browser gives the folder only as one finished zip, and a broken download leaves no usable zip, so a half-synced folder can't reach the editor in this workflow. If Ste ever installs the Drive app, this check comes back.

## Decision 196: what to look at

`crates/pe-engine/src/tone/power.rs` (new), `encode.rs`, `levels.rs`, `stage.rs`, `reference.rs`, `mod.rs`. The full write-up is handover decision 196; in short:

- **`power(x, y)` and `power_lanes::<N>`** in plain f64 arithmetic: x = m·2^e with m in √½..√2; log2 m by the atanh series to s^19; 2^f by its series to f^13, f in −½..½; both by Estrin's scheme; y split by Veltkamp so y·e is exact. 0 gives 0; anything else the series can't take (negative, subnormal, infinite, NaN, a result outside the normal range) falls back to `powf`, as before.
- **Where it is used:** `encode_f64`, `decode_f64`, `levels_f64` and `LevelsPlan`, so the screen, export, preview, histogram, eyedroppers and tables all take it. **The references keep the system's `powf`** (`encode_by_powf`, `decode_by_powf`, `reference_levels`), so the tests compare the stage with libm, not with itself.
- **Eight at a time:** the exact path's encode and Levels go a column of the 64-pixel block at a time (`by_lanes`, `encode_f64_lanes`, `LevelsPlan::apply_lanes`, `levels_part_lanes`); the histogram's `apply_with_curves_input` takes the same blocked path (`run_blocked`). Each value gets the same operations alone or in lanes, so the result is the same bit for bit. `blocked_run_is_the_per_pixel_loop_bit_for_bit` now covers the histogram path too.
- **Accuracy:** stage against `reference_tone` worst 6.0e-7 (unchanged; rule 8.6e-6); Levels and Curves against the reference 5.7e-10; `decode_f64(encode_f64(x))` 1.8e-15 (rule 1e-12); golden `tone_colour.tif` largest difference 1 (as before, ±2 allowed).
- **Same bits on every machine, by design:** only IEEE + − × ÷ and bit operations on the main path. No test compares the two machines' bits directly.
- **Tests,** each seen failing first: five in `power.rs`, `the_powers_are_the_stages_own` (encode.rs), `the_gamma_takes_the_stages_own_power` (levels.rs).

## Speed

| | Before (code at `1f5a407`) | After (pinned code) |
|---|---|---|
| Laptop, `Lots.tif` drag, five tools | 18.6 a second (3 frames) | **26.0 to 27.0** (2 frames) |
| Laptop, `BAD.tif` drag | 28.4 | 28.4 to 28.6 |
| Laptop, histogram `Lots.tif` / `BAD.tif` | 1842 / 1226 ms | 1627 / 871 ms |
| Mac, `Lots.tif` drag (old and new run in turn, battery) | 28.8 | 28.8 |
| Mac, `BAD.tif` drag | 35.0 to 35.4 | 33.8 to 36.2 |
| Mac, tone stage alone `Lots.tif` | 176 to 177 ns a pixel | 180 to 181 |
| Mac, histogram `Lots.tif` / `BAD.tif` | 1440 to 1490 / 879 to 917 ms | 1107 to 1118 / 671 to 683 ms |

The gain is the laptop's: macOS's `powf` was already about as quick as ours eight at a time, so on the Mac the drag is unchanged and the stage alone is 2 to 4% slower (too little to show). **`Lots.tif` on the Mac stays short of its 30 target, at about 29** (28.8 on battery in these runs; 29.0 to 29.4 in decision 194). `BAD.tif` is over. The laptop target (15) is met on both. Results file, decision 196 and "Step 31".

## Already known: please don't report these again, but do say if you think we've judged one wrongly

Everything in the previous brief's list still stands (Windows thumbnail cache and hard links; a sidecar temporary file left after a crash; one save of identical content after a drag that returns; the Levels Photoshop comparison files not in the repository; the old `thumbs/` folder left for Ste; OneDrive dropped; CI only when asked, Windows only). Added:

- **Mac `Lots.tif` short of 30** (above).
- **One unexplained early Mac run** of `BAD.tif` gave 45 to 47 a second; it did not come back for either version a few minutes later, so the side-by-side figures are the ones we stand on.

## Where to read first

- `docs/superpowers/plans/2026-11-14-stage-2-handover.md`: decisions 195 and 196; On the PC, steps 30 and 31; Open items, "Left before the merge".
- `docs/superpowers/plans/2026-11-14-stage-2-results.md`, from "PC step 30" on.
- Our response to your last review, `docs/Reviews/2026-11-27-response-to-stage-2-loose-ends-review.md`.

## Out of scope

- Stage 3 and later.
- `samples/` (real scans) is not in the zip, so the tests that need it skip; their results on both machines are above.
- The laptop's figures can't be measured again without the laptop; each is recorded with its commit.

## What we'd like back

- **The same format as before:** a score, a decision, and findings with ID, severity, location, cause and, where possible, a reproducing sequence; regression tests for confirmed findings in a separate file.
- **Your decision on the merge into `main`** at the pinned code, and any conditions, saying which come before the merge.
