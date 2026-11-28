# Response to the stage 3 plan review

**Date:** 28 November 2026
**Review:** `docs/Reviews/PhotoEditor-stage-3-plan-review.md` (8/10, targeted revisions S3-P1 to S3-P8), and the in-house review `docs/Reviews/2026-11-28-in-house-review-stage-3-plan.md`.
**Plan revised:** `docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md` (and PLAIN), on branch `stage-3-negative-conversion`. Each change in the plan carries the IDs it answers, for example *(A1, S3-P7)*; overlapping findings have one fix. Design section 7 amended (28 November).

Every finding is accepted. Below: what the plan now does for each of the review's items, Ste's decisions on C1 to C15, and two decisions Ste made after the reviews.

## Decisions Ste made after the reviews (28 November)

1. **Auto does colour only; the trim is set by hand.** Ste trims by hand in SilverFast today instead of its automatic frame. His double exposures overlap frames and he extends 120 frames on purpose, so a scan often has border on its long edges only and picture running off its ends, and where the picture ends is his choice. Auto still finds the border internally, to read the base and to keep the border and holder out of its statistics; it stores nothing. With a hand trim set, Auto measures inside it. (Design 7 amended; plan Global Constraints, Tasks 6, 7, 12; calls C4, C5.)
2. **Long scans are in scope.** The longest are a strip of three 6 × 6 frames (the 120 holder's length) and a six-frame 35 mm strip: about 2½ to 3 times a 120 frame. Auto reads a level chosen by its short side; generated strips with border on the long edges only and overlapping exposures are in Task 7's tests; the strip's peak memory (< 2.5 GB) is a target and its open time and drag rate are measured on both machines (Tasks 9, 17).

## The review's items

| ID | What the plan now does | Where |
|---|---|---|
| S3-P1 | One rounding boundary: f64 tables (entry `k` is the reference at exactly the cached f32 value), the matrix in f64 summed in a fixed order, rounded to f32 **once** at the conversion's output, before the unchanged tone stage. 1.5 MiB per plan; up to 4.5 MiB alive in a drag, counted in peak memory. Tested end to end with your codes `[25164, 24815, 57679]`, 10,000 mixed and near-cancelling triples, and your master Levels (black 0.0028569675050675869, gamma 9.99), with identity and nonidentity tone. The maths itself is checked against hand-worked values; the exhaustive per-channel test is kept and named for what it checks (indexing). Strict rise is promised only before rounding. | Task 4; Architecture |
| S3-P2 | `reachable_density(c) = log10(base_c / V_FLOOR)`; `make_valid` keeps the white point within it and `validate` refuses beyond it, so every valid white point is met by some input (test over bases from `BASE_MIN`). Black and White set the **pre-contrast, pre-exposure** ends (`t = 0`, `t = 1`); with exposure +1 the white sample comes out at 2, tested. An end that would need `make_valid` to move it is refused, changing nothing, with a message. Endpoint identities are tested only for inputs above the floor. Saved and reopened unchanged. | Tasks 2, 4, 11 |
| S3-P3 | Two sample products: the base, black and white eyedroppers average scanner values and trace the conversion in f64; stage 2's eyedroppers convert each pixel, average the working values, then trace tone. Your 5 × 5 patch is in the test, also at a tile edge, turned and after a conversion change. The histogram converts first; `Develop::convert` and `apply_with_curves_input` supply the Levels-input and Curves-input products, with expected-bin tests. | Task 5 |
| S3-P4 | No late merge. While Auto works, edits wait (a short starting state; switching and closing still work); its answer is applied only if the opening, version, document (`Arc::ptr_eq`) and request number all match, else dropped. Applied as the history's starting point (`History::replace_start`); exits defined for success, failure (default conversion and a badge), and a dropped answer; per version (each version gets Auto when first shown); Discard and Start again work Auto out again. *Auto* pressed later, *Detect*, Reset and presets are ordinary undoable edits. | Task 8; call C10 |
| S3-P5 | Task 1's reused Levels input is keyed on everything before Levels (opening, level, tile, whole geometry including the trim, film, profile, balance, and the conversion from Task 5), built from the same fields as `same_levels_input`; one key kept, the cache dropped whole when the key changes (lifetime by key, as the engine has no drag-end signal); its bytes charged to the tile cache's budget with the uncached path as fallback. Tested mid-drag across turns, balance and conversion changes; judged on the full five-tool drag, not Levels alone. | Task 1 |
| S3-P6 | While the base eyedropper is armed, the viewer shows the whole scan (the trim tool's kept view) with the trim outlined; clicks land in level 0 source coordinates; the saved trim never changes; restored on Esc, switch or completion. Tested at every turn with the border wholly outside the trim. Stage 2's samplers and Black/White stay inside the kept picture. A scan with no border is offered the roll's base instead. | Task 11 |
| S3-P7 | Global constraint: no rayon while holding a lock. Plans are built sequentially with no lock held and published with a checked insert. Test: a two-thread pool, 64 tiles, 50 conversion changes, under a deadline. | Global Constraints; Tasks 4, 5 |
| S3-P8 | A shoulder above white: `P` never reaches `1 + HEADROOM` (two times white at exposure 0), and a fixed floor below black (about −0.0101), so `L` stays inside `(−0.0102, 2) × 2^exposure` for every input of every valid conversion. Contrast now acts before the curve with a fixed range, so the floor no longer deepens with contrast. Tested: every table entry inside the bound; a 64-pixel row with one opaque pixel through the existing `Resizer`; a resized JPEG and stored preview of a frame with one opaque pixel. Stage 2's working space stays unclamped. | Task 4 |
| Base provenance | `Conversion.base_from` (`Default`, `Border`, `Roll`, `Estimated`, `Picked`, `Preset`) is stored; the "estimated" badge follows it across reopens; a film-base preset made from an estimate stays `Estimated`. `Conversion.recipe` (1) records the curve and constants, so a later tuning keeps saved edits looking as they did. | Tasks 2, 8, 13 |
| Roll reuse | The roll setting is stored only by an explicit *Use for this roll*, with its film kind, ticks and channel count; it is checked when read and used only where it fits. Presets split into a film stock (no base) and a film base. | Tasks 8, 10, 13 |
| Border detection | Generated negatives with open and opaque holders, sprocket holes, partial borders, strips with overlapping exposures, fog and single-colour scenes; integer sums in a fixed order and a same-bits test. With Auto no longer trimming, an uncertain detection can't remove picture. | Task 7 |
| Plans apart from tone | Conversion plans cached by (conversion, channels, matrix), apart from tone: `a_tone_drag_builds_no_conversion_plan`. Plan build time and cold open (reduced level, Auto, plan, first sharp converted frame) measured on both machines; the split-view conversion drag measured. | Tasks 5, 9 |
| Benchmark | The pair asked for early, before the constants settle; two or three other scenes as checks; the comparison is colour-managed and reports alignment and crop. | Task 16 |
| Migration | `read_older`'s tone reset moves inside the format 1 and 2 arms; formats 1–3 reset the new fields; format 3 tone kept in every version, pinned by a fixture written by the stage 2 code. Format 1 presets keep loading. Baseline hashes recorded from the stage 2 code on both machines before any rendering change. | Tasks 2, 5, 13 |

On your note about Ste's raw sample: agreed. Its saved curve is **kept** when it is first converted; Ste can reset it himself (call C16). The in-house review had suggested resetting it; Ste chose to keep it.

## C1 to C15: Ste's decisions

Ste accepted the reviews' recommendations on 28 November.

| Call | Decision |
|---|---|
| C1 | Keep: one temperature/tint pair, in Colour Balance. |
| C2 | Keep: linear Adobe RGB as the chosen rendering of the positive, checked on real scenes and against SilverFast; the input profile is ignored for raw negatives (identity linearizer, picker hidden). |
| C3 | Modified: contrast pivots at the middle density; soft toe; bounded shoulder; constants tuned on the benchmark and other scenes, recorded as a recipe. |
| C4 | Modified: a first recipe; measured inside the hand trim if set; tested on coloured, low-contrast and single-colour scenes. |
| C5 | Modified further by Ste: the trim is by hand only, on raw negatives and raw slides. |
| C6 | Modified: special film starts from the roll setting Ste deliberately stored, if it fits; never from the last-edited frame. The notice says automatic colour alignment was skipped. A tick added later doesn't erase an existing conversion. |
| C7 | Keep, with the corrected sampling and endpoint rules (S3-P2, S3-P3, S3-P6). |
| C8 | Modified: roll base or a stored, identified estimate; the base's source is persisted. |
| C9 | Keep, with every exit defined. |
| C10 | Replaced: edits wait while Auto works; stale answers dropped. |
| C11 | Modified: Auto again keeps exposure, contrast and balance; *Detect* changes the base only; Reset keeps base and trim; Off is the negative with tone tools on, and exports that way. |
| C12 | Keep, with the before document following conversion changes and holding still during a conversion drag. |
| C13 | Modified: film stock and film base are separate groups; never the trim; channel counts must match. |
| C14 | Keep: unconverted scans marked; a failed or dropped Auto is not taken for a conversion. |
| C15 | Keep as initial ranges, checked on difficult real scans before the merge. |
| C16 to C18 (new) | Old raw-negative tone kept; opening a raw negative saves Auto's result; tone-only presets written as format 1. |

## In-house findings

All accepted and folded in (A1 to A19, B1 to B17, C1 to C14, C-M1 to C-M8). C-M9 recorded that the raw sample's TIFF matches the plan's assumptions; no change was needed.

## Next

Ste reads the PLAIN plan; then a focused recheck of the revised plan.
