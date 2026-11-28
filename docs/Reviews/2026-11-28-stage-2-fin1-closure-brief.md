# PhotoEditor: stage 2, S2-FIN1 closure for the merge decision (brief)

**Snapshot:** `PhotoEditor-stage-2-fin1-closure.zip`. The archive comment gives the commit on branch `stage-2-tone-colour`. **The code is as at `6435003`**: everything under `crates/` is exactly `e71fe9e`'s (the code you reviewed at `1876293` plus the S2-L1 fix, decision 195), plus your `crates/pe-engine/tests/review_stage2_final_precision.rs`. The commits after `6435003` add documents only (`git diff 6435003 HEAD -- crates Cargo.toml Cargo.lock` is empty).

**Previous round:** `PhotoEditor-stage-2-final-review.md` (snapshot `a2d3389`, code `a532c53`): 9/10, **hold this revision's merge on S2-FIN1 (P2)**. Everything else closed or accepted. Our answer: `docs/Reviews/2026-11-28-response-to-stage-2-final-review.md`.

## What this round is for

1. **Confirm S2-FIN1 is closed** by your repair option 1: decision 196 taken out of stage 2 (Ste's choice), recorded as decision 197.
2. **Your decision on the merge into `main`** at this one pinned code revision.

## The repair

- `git diff e71fe9e 6435003 -- crates` shows only the added test file. `tone/power.rs` is gone; `encode_f64`, `decode_f64`, `levels_f64`, `LevelsPlan` (scalar and lanes) and the histogram's path are back on the system's `powf` with decision 194's blocks of 64. Every caller you named is covered, not only the public helper.
- References, the near-black tests (S2-B1-R1) and all tolerances are unchanged. Your candidate fallback patch was not used: with 196 out there is nothing for it to patch.
- Your two tests: confirmed failing on `a532c53` first (**2 failed**, release); **2 passed** after, on both systems, normal and release profiles.

## Checks at the pinned code

| | Windows (PC, step 32) | macOS (Mac) |
|---|---|---|
| Revision run | `b9cf469` (code = `6435003`) | `6435003` |
| fmt, clippy `-D warnings`, licences | pass | pass |
| `cargo test --workspace` | **1067 passed, 0 failed, 4 ignored** | **1084 passed, 0 failed, 10 ignored** |
| `review_stage2_final_precision` (release) | 2 passed | 2 passed (normal and release) |
| Release golden | 9 of 9 | 9 of 9 (`tone_colour.tif` largest difference 1, as before 196) |
| Release samples | pass | pass |
| Golden files | unchanged | unchanged |

Counts: PC = step 30's 1065 plus your two; Mac = 1082 (at `66c2a61`) plus your two (the raw sum of `test result` lines is 1085, the child helper as before).

**One stray failure on the PC, disclosed:** the PC's first workspace run (without `--no-fail-fast`) stopped once on `pe-app --test persistence`, `a_second_discard_after_a_late_save_changes_nothing` (stage 1, IH-4; `assertion failed: !w.state().dirty()`, line 1600). Neither the test nor the code it tests changed since step 30, where it passed. `cargo test -p pe-app --test persistence` then passed **20 runs of 20**, and the full `--no-fail-fast` rerun passed. We take it as a one-off timing failure in the test, not a product fault, and have not changed anything for it. If you think it deserves a look before the merge, say so. Results file, "PC step 32".

## Speed (the rollback's own check, as you asked)

| | Before 196 (step 30 / step 31's "before") | Now (pinned code) |
|---|---|---|
| Laptop `Lots.tif` drag, mains | 18.6 to 18.8 a second | **18.8** (3 frames) |
| Laptop `BAD.tif` drag | 28.2 to 28.4 | **28.2** (2 frames) |
| Laptop stage alone `Lots.tif` / `BAD.tif` | 257 to 259 / 253 to 256 ns a pixel | 254 / 251 |
| Laptop histogram `Lots.tif` / `BAD.tif` | 1842 / 1226 ms | 1870 / 1224 |
| Mac `Lots.tif` drag, battery | 28.8 | 28.6 |
| Mac `BAD.tif` drag | 35.0 to 35.4 | 38.6 |

The laptop target (15) is met; the Mac's `Lots.tif` stays about 0.6 to 1.4 short of 30 (decision 164's accepted exception), `BAD.tif` over. The decision 196 figures (laptop 26 to 27) no longer apply. The Mac's stage-alone figure read higher in its one run (203 against 176 ns a pixel earlier the same morning, same code); the drag and full redraw agree, so we put that down to the machine's state.

## Already known

Everything in the two previous briefs' lists still stands (Windows thumbnail cache and hard links; a sidecar temporary left after a crash; one save of identical content after a drag that returns; the Levels Photoshop comparison files not in the repository; the old `thumbs/` folder; OneDrive dropped; CI only when asked; the incomplete Drive copy not applicable to Ste's website workflow, as you accepted). Added: the one-off PC test failure above.

## Where to read

- `docs/superpowers/plans/2026-11-14-stage-2-handover.md`: decision 197; On the PC, step 32.
- `docs/superpowers/plans/2026-11-14-stage-2-results.md`: "Decision 196 taken out" and "PC step 32".
- Our response, `docs/Reviews/2026-11-28-response-to-stage-2-final-review.md`.

## Out of scope

Stage 3 and later; `samples/` (real scans) is not in the zip, so tests that need it skip (results above); the laptop's figures can't be remeasured without the laptop.

## What we'd like back

A score, a decision and any findings in the usual format, and **your decision on the merge into `main`** at this pinned code, with any conditions and whether they come before the merge.
