# In-house check of the revised stage 3 plan

**Date:** 28 November 2026
**Plan checked:** `docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md` at `b0845d8` (the revision for the in-house and outside reviews). The recheck pack (`884d5da`, same plan) had already gone to the independent reviewer before this check finished.
**How:** one fresh read-only reviewer, against both reviews and the code. Billy spot-checked IH2-N5 (`same_levels_input`, `doc.rs:86-90`) and IH2-N6 (`History` is in `crates/pe-engine/src/history.rs`).

**Outcome:** accepted. **The plan is not changed yet**: these are folded in together with the independent recheck's findings, so the reviewer's line references stay valid.

**Checked and correct:** Task 4's curve, numerically: `P(0) = 0` and `P(1) = 1` exactly; `t = 1` gives exactly `2^exposure` at contrast 0; line and shoulder meet with the same slope (4.6517); floor −0.010101, `P(6) = 2 − 7.9e-11`, so the bound `(−0.0102, 2) × 2^exposure` holds; `t = 0.5` fixed at every contrast; a Lanczos-3 halving of a grey row with one opaque pixel stays inside `[−0.05, 2.1]` (lowest −0.036). Every finding ID has a real change; no leftover wording says Auto trims; every Review Focus test exists in a task; the plan's other code references are right.

## Must fix

| ID | Finding | Change |
|---|---|---|
| IH2-M1 | Task 4: the reference says `log10(base / v′)`, the tables `log10(base) − LOG_V[k]`; they differ in the last bits for about 57 % of entries, so `the_table_indexes_the_reference` fails as written | Define the reference as `log10(base_c) − log10(v′)`, both from the f32 values, `LOG_V[0] = log10(V_FLOOR)`; `trace` the same |

## Should fix

| ID | Finding | Change |
|---|---|---|
| IH2-S1 | Task 7: when bare light covers over 0.1 % of the level (open holder, sprocket holes), the first-pass `P` *is* bare light, so nothing is ever "open" and the open holder is taken as border: `auto_ignores_an_open_holder_and_sprocket_holes` can't pass | Find bare light first by an absolute rule (the brightest mode, a gap of at least `EDGE_STEP` to the next), then `P` without it |
| IH2-S2 | Task 7: per-line medians need a histogram per line: at 4,096 bins × 3 × u32, about 150 MB (120 frame), 270 MB (120 strip), 700 MB (six-frame 35 mm strip). And the 35 mm strip, in scope, is generated and measured nowhere | Name the per-line bin count (e.g. 256 × u16) and count it in peak memory; a generated six-frame 35 mm strip with sprocket holes (about 29,000 × 3,000) in Task 7's tests, `auto_is_quick`, Tasks 9 and 17 |
| IH2-S3 | Task 11 uses the kept whole-scan view that Task 12 builds | Build it in Task 11; Task 12 reuses it |
| IH2-S4 | Two Task 4 tests need Task 5 (Develop, export); the JPEG half of the speck test can't catch a ring (and JPEG blocks would spread it anyway) | Move both halves to Task 5; the export half as 16-bit TIFF, asserting the bound inside the filter's reach; the preview asserts the bound |
| IH2-S5 | Task 5: a checked insert lets every drawing thread build the same plan on each drag step (wasted cores on the laptop), and makes "stays at one" flaky | An `Arc<OnceLock>` in-flight slot put in under the lock, built outside it; waiters block without rayon; count builds |
| IH2-S6 | Task 8: `replace_start` "always holds" is false after a scan-type change whose Auto answer was dropped and asked again | The film-setup change committed coalesced; the apply rule for a re-asked Auto when the newest step is that change; tested |
| IH2-S7 | Auto pressed again and *Detect*: whether edits wait, what shows, no `replace_start`; `Job::Auto` has no mode; no API for Detect or for the 50th percentile Task 11 needs | `mode: Start \| Again \| DetectBase` on `Job::Auto`; the measured area and its 50th percentile in `AutoResult` (or a named `Renderer` function) |
| IH2-S8 | Task 2: `validate` refuses `recipe != 1`, so a future recipe would read as a damaged file (and *Start again* could supersede newer edits) | `recipe > RECIPE` is "made by a newer version" (read-only), or a new recipe always bumps the format |
| IH2-S9 | Task 5 treats any scan the user marks "Raw negative" as linear, against the reviewer's C2, without a recorded decision | Record a decision; a notice when a scan without the raw markers (Negative, Gamma=1) is marked raw negative, or offer it only for such scans |
| IH2-S10 | S3-P3's reduced-level point is missing: converting a reduced level vs shrinking the converted full-size picture, on real textured scenes | Task 16: ΔE between the fit-level conversion and the downsampled level-0 conversion, on the benchmark and other scenes |
| IH2-S11 | Smaller gaps: specks along trim edges and with tone on (S3-P8); trims, zoom levels, profiles and versions in Task 1's test (S3-P5); both exposure extremes on White (S3-P2) | Add the cases to the named tests |

## Minor

| ID | Finding | Change |
|---|---|---|
| IH2-N1 | A white point pulled to `reachable_density` in f32 can round above it, and `validate`'s tolerance accepts a little above, so `every_valid_white_point_is_reached` can fail | Round down to the largest f32 at or below; no upward tolerance on this bound |
| IH2-N2 | Task 11's "t within 1e-6" breaks at small spans (about 4.8e-6 at `MIN_SPAN`) | Name the spans, or 1e-5 |
| IH2-N3 | Task 11's "film base too dense" refusal can't happen (a sample's density is at most reachable) | Test the real refusals (white at or below black + `MIN_SPAN`; a sample brighter than the base) |
| IH2-N4 | `Conversion::neutral` can be invalid on a base under about 7.6e-4 | `neutral` ends with `make_valid` |
| IH2-N5 | Task 1 says `same_levels_input` "already compares most of these": it compares only `film`, `input_profile` and `tone.balance` (`doc.rs:86-90`) and leaves out geometry on purpose | One shared helper for the document fields before Levels, plus opening, level, tile and geometry; Tasks 5 and 6 extend the test with a conversion and a trim change |
| IH2-N6 | `History` is in `crates/pe-engine/src/history.rs`, not `pe-app` | Fix the paths (File Structure, Task 8) |
| IH2-N7 | File Structure names `DevelopTrace`, which no task defines | Use Task 5's `ToneTrace` / `ConversionTrace` |
| IH2-N8 | Global Constraints say the eyedroppers see the user's trim; the base eyedropper sees the whole scan | "except the film-base eyedropper" |
| IH2-N9 | Task 8 clears the trim only from raw negative to developed; raw positives can be trimmed too | Raw positive to developed clears it as well |
| IH2-N10 | Task 8 doesn't say Auto is never asked for a frozen photo, so it would be asked again every frame | Never asked while frozen |
| IH2-N11 | C18 half checked: also check at `71d216e` that a tone-only preset written by the new build loads there | Add to Task 13's worktree check |
| IH2-N12 | The PLAIN plan's "order of work" is misnumbered | Renumber |
