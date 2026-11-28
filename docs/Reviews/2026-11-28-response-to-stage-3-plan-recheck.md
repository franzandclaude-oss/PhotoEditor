# Response to the stage 3 plan recheck

**Date:** 28 November 2026
**Recheck:** `docs/Reviews/PhotoEditor-stage-3-plan-recheck.md` (9/10, building can start; R1 to R3, M1 to M2). Also folded in: the in-house check of the same revision, `docs/Reviews/2026-11-28-in-house-check-of-revised-stage-3-plan.md` (IH2-).
**Plan:** `docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md` (and PLAIN). Each change is marked with its ID.

All accepted. No product decision changed.

| ID | What the plan now does | Where |
|---|---|---|
| R1 (and IH2-N1) | Reachability is checked **exactly**, not on the 0.001 read grid: the effective white (with balance), in f64 from the stored f32 values, must be ≤ `reachable_density` (written as `log10(base) − log10(V_FLOOR)`). `make_valid` sets highlights to the largest f32 whose effective white is at or below it, and is idempotent. Your case (base `1e-4_f32`, white `1.1179_f32`) is a named test, with ±100 highlight balance and save/reopen; `every_valid_white_point_is_reached` includes it; `neutral` ends with `make_valid` (IH2-N4). | Tasks 2, 4 |
| R2 (and IH2-S1) | Bare light and opaque are found **before** any base, from edge plateaus (runs of lines with stable transmission and channel ratios): a plateau brighter than the next inwards by `EDGE_STEP` in every channel, or clipped at full scale, is bare light; the first plateau inwards with at least 2,000 pixels is the film-border candidate and seeds `P`; only then are pixels classed open or opaque. With no credible film border the base is `Roll` or `Estimated`, never `Border`. Your 160 × 128 case, margins of 2, 10 and 30 pixels, neutral and coloured film, long-edge-only borders and sprocket holes are in `auto_ignores_an_open_holder_and_sprocket_holes`, checking the base and its source. | Task 7 |
| R3 | The starting state is owned by `(photo, opening, version, request)`; identity is checked before success or error; a non-matching answer is ignored and changes nothing, including the current wait; switching away cancels the old owner. `a_late_auto_after_switching_away_and_back_is_dropped` holds A and B, releases A (B still waits), then B (one conversion), and repeats with A failing and A late. | Task 8 |
| M1 | A generation key (opening, whole geometry, and the document fields before Levels from one shared helper, `EditDoc::before_levels_key()`) with entries addressed by `(level, TileId)`; a generation change drops all; borrowed entries charged to the budget; tested over two tiles and two steps, and across turns, balance, profile, version, zoom level, conversion and trim. The time box and the accepted stage 2 exception stand. | Task 1 (IH2-N5 corrected the claim about `same_levels_input`) |
| M2 (and IH2-S4) | Exact locality is asserted on the linear resized values and on a 16-bit TIFF export; JPEG exports and stored previews allow differences within the filter's reach widened to whole 16 × 16 blocks, elsewhere within 2 levels, and check that nothing inside passes the bound. The export and preview halves move to Task 5 (they need `Develop`); a speck on each trim edge is Task 6's. | Tasks 4, 5, 6 |

## The in-house check (IH2-)

| ID | Done |
|---|---|
| IH2-M1 | The reference is `log10(base) − log10(v′)`, the same form as the tables, `trace` and `reachable_density`; `LOG_V[0] = log10(V_FLOOR)` (Task 4) |
| IH2-S2 | Per-line statistics at 256 bins of u32 (about 17 MB for the 120 strip, 48 MB for the 35 mm strip), counted in peak memory; a generated six-frame 35 mm strip with sprocket holes in Tasks 7, 9 and 17 |
| IH2-S3 | The kept whole-scan view (`WholeScanView`) is built in Task 11 and reused by Task 12 |
| IH2-S5 | An in-flight `OnceLock` slot, so each plan is built once; builds counted (Task 5) |
| IH2-S6 | `History::replace_newest` for Auto after a scan-type change, however often it is asked again (Task 8) |
| IH2-S7 | `AutoMode { Start, Again, DetectBase }`; `AutoResult` carries the measured area and its median transmission; Again and Detect wait like Auto and are ordinary undo steps (Tasks 7, 8, 10, 11) |
| IH2-S8 | A recipe above 1 is "made by a newer version" (read-only), not damaged (Task 2) |
| IH2-S9 | Decision 201: a scan marked raw negative by hand without SilverFast's raw markers gets a notice (Task 5) |
| IH2-S10 | Task 16 step 2b: fit-level conversion against the shrunk level-0 conversion, ΔE on real scenes |
| IH2-S11 | Specks on trim edges and with tone on; Task 1's test across trims, zoom levels, profiles and versions; White at exposure −3 and +3 |
| IH2-N2, N3 | Eyedropper tolerance 1e-5 at named spans; the impossible "base too dense" refusal replaced by the real ones (Task 11) |
| IH2-N6, N7, N8, N9, N10, N11, N12 | `History` path; `DevelopTrace` removed; the base eyedropper's exception in Global Constraints; raw positive → developed clears the trim; never asked while frozen; the tone-only preset loads on the stage 2 build (checked); the PLAIN plan's numbering |

## Next

Building starts with Task 1. The next independent review is the engine milestone at the end of Task 9, with the evidence the recheck lists.
