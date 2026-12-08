# Stage 3: Negative Conversion Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A raw negative from SilverFast HDR/HDRi RAW (colour or black-and-white, 35 mm or 120) opens as a good positive, close to what SilverFast would have made, and can be adjusted by hand (including trimming its film border) until it matches or beats it, on the Mac and the Windows laptop. Long scans (a strip of three 6 × 6 frames, the 120 holder's length; a six-frame 35 mm strip) work too, which matters for Ste's double exposures and extended frames. When the benchmark frame passes in Ste's judgement, **Ste switches all new scanning to RAW** (design 15, row 3).

**Architecture:** A raw negative's tiles are cached as the scanner recorded them (linear, one value per dye channel, no colour transform). A new **conversion stage** in `pe-engine` runs per row ahead of stage 2's tone stage. Per channel, it divides by the film base, takes density, maps each channel's own black and white points to 0 and 1, applies contrast about the middle density, then a print-like curve with a soft toe below black and a bounded shoulder above white, and exposure. A fixed matrix then takes the three results into the working space. Every per-channel step depends on the channel's value alone, and a 16-bit scan's values are whole numbers at every pyramid level, so each channel's conversion is a **65,536-entry f64 table**; the matrix is applied in f64 and the result **rounded to f32 once**, at the conversion's output, before stage 2's unchanged tone stage (Task 4, S3-P1). A conversion drag rebuilds three tables and re-runs the rows; it never touches the tile cache, and a tone edit never rebuilds the tables. One `Develop` (conversion, then tone) serves the screen, export, the stored preview, the histogram and the samples, so they cannot drift apart. The border trim is part of `Geometry` and is **set by hand only** (Ste, 28 November: Auto does colour only, as Ste uses SilverFast today). **Auto** runs once on the worker: it finds the film border internally, reads the film base from it, and sets each channel's black and white points from the picture, keeping the border and holder out of its measurement; it never trims. A document that is not a raw negative skips the conversion entirely, so every output of a scan that is not a raw negative stays byte for byte the same (reworded: in-house review, calls for Ste).

**Tech Stack:** As stage 2 (Rust 2024, egui/eframe 0.37 on wgpu, lcms2, serde, rayon, blake3). No new crate is expected. Anything new goes through `cargo add`, a licence check, and Ste's OK if it is outside the allow-list.

**Branch:** `stage-3-negative-conversion`, from `main` at `38d00c4` (code `71d216e`: stage 2, merged 28 November 2026, and the hidden edits files, decision 198).

**Reviewed:** in-house review (`docs/Reviews/2026-11-28-in-house-review-stage-3-plan.md`, `8b5a2a2`) and the independent review, 8/10, targeted revisions (`docs/Reviews/PhotoEditor-stage-3-plan-review.md`, `17d3a7d`). **Revised 28 November** for every finding of both, Ste's decisions on the calls, and two decisions of Ste's made after the reviews: Auto does colour only (the trim is by hand), and long scans (strips) are in scope. Each change is marked with the finding it answers, for example *(A1, S3-P7)*; overlapping findings have one fix. The answers to each finding and call: `docs/Reviews/2026-11-28-response-to-stage-3-plan-review.md`. **Rechecked:** the independent reviewer's focused recheck gave **9/10, building can start** (`docs/Reviews/PhotoEditor-stage-3-plan-recheck.md`), with five task-level corrections, R1 to R3 and M1 to M2; an in-house check of the same revision found 24 more (IH2-, `docs/Reviews/2026-11-28-in-house-check-of-revised-stage-3-plan.md`). **All are folded in** (28 November), marked like the others, for example *(R2, IH2-S1)*. The next independent review is the engine milestone at the end of Task 9.

**Spec:** `docs/superpowers/specs/2026-11-11-photo-editor-design.md`, sections 4.2 ([B] 3b, [C] 4), 4.3, 4.5, 5.4, 6.2 (amended 27 November), 6.3, 7 (amended 28 November: the trim is set by hand; Auto measures colour only), 11.1, 12.1, 13 and 15 (row 3). The stage 2 follow-ups: `docs/superpowers/plans/2026-11-14-stage-2-handover.md`, Open items (the outside reviewer's Mac speed letter, 28 November).

## Global Constraints

Carried from stages 1 and 2, unchanged:

- The original scan is never opened for writing, never overwritten, never offered as an export target.
- `pe-io`, `pe-color`, `pe-engine` and `pe-sidecar` do not depend on `pe-app`, `egui`, `wgpu` or any windowing crate.
- No full-image `f32` buffer exists at any time. Float data exists per tile or per row band only. **Auto's statistics** (column and row means, percentiles) are gathered by streaming tiles or rows of one reduced level into fixed-size accumulators (integer sums, histograms), never by building a float copy of the level *(C-M8)*.
- Permissive licences only (the stage 1 allow-list). Add crates with `cargo add`; commit `Cargo.lock`.
- Every public type derives `Debug`. Error enums derive `Debug, thiserror::Error`. Files under `tests/` begin with `#![allow(clippy::unwrap_used)]`.
- Colour: working space linear ProPhoto (ROMM), D50, `f32`, unbounded until quantisation. Conversions relative colorimetric with black-point compensation. All 8-bit output dithered.
- Greyscale scans stay single-channel through the engine until toning or output. **A black-and-white raw negative is converted on its one channel** and stays single-channel.
- User-facing errors are plain sentences saying what happened and what to do. No panic reaches the user from a bad file, a bad preset or a bad edits file.
- Sizes and counts read from a file are untrusted. Every list read from an edits file or a preset file is bounded while it is read, not after (the IH-14 rule).
- **Nothing deletes by name** except export's own temporary file (decision 36) and a save's own `create_new` temporary file. This stage adds no delete.
- Every file of the edits family is made hidden (decision 198). Nothing in this stage writes one any other way.
- The UI thread does no pixel work and no file I/O (no exceptions since decisions 182 to 184). Auto, samples, presets and the folder memory all run on the worker.
- **Late replies never land on the wrong photo** (stage 2, B4 and B5). Every worker reply that leads to an edit (Auto, samples, presets) carries the photo, the version and the document it was asked for, and is dropped if any no longer matches. Drags carry drag tokens. Samples carry the tool use and a sequence number.
- **Values are always valid.** As `Tone::make_valid` / `Tone::validate` do for tone (stage 2, A1 and R-C5), `Conversion::make_valid` and `Conversion::validate` (Task 2) do for the conversion, and `Trim::make_valid` / `Trim::validate` for the trim. Panels, eyedroppers, Auto, presets, Copy from previous, the folder memory and `PhotoState::apply_edit` pass through `make_valid` *(C2)*; reading checks with `validate`, and a failing edits file is corrupt, a failing preset unusable, a failing folder memory entry ignored. `make_valid` leaves alone everything `validate` accepts (one shared tolerance rule, as `Tone` shares `grid_steps`), so a valid value never changes on an edit *(C14, A14)*.
- **No rayon while holding a lock** *(A1, S3-P7)*. Nothing waits on parallel work (`rayon::join`, `par_iter`, a scope) while it holds a renderer or cache lock: a tile thread waiting on rayon picks up other tile jobs from its pool (`worker.rs:750-756`), and one of them asking for the same `std::sync::Mutex` on the same thread freezes the app. Tables and plans are built with no lock held and published with a checked insert.
- **The golden files are never rewritten.** `golden.rs` writes only the files named in `PE_REGEN_GOLDEN`, and only names in its `GOLDEN_FILES` list (Task 17 adds the two new names, *C-M3*). Every task that touches rendering ends with `git diff --exit-code crates/pe-engine/tests/golden/` on the five existing files.
- None of Ste's photographs are committed. CI uses generated fixtures. Tests needing `samples/` skip when it is absent.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo deny check licenses` pass before every commit. The Mac runs the four gates before every commit; the PC runs them at each milestone. CI runs only when asked, and only on Windows.
- Pushing: Ste's standing OK covers each finished, checked step on this branch (gates passed, the step's check done), and docs. Merging into `main` needs Ste's say-so after he accepts the stage.

New for stage 3:

- **One pipeline.** `Develop` (Task 5) is the only way pixels go from cached tiles to finished values. The five places that apply tone today (`render.rs` display tiles and `sample`; `render_preview`, a free function that builds `ToneStage` itself; `export.rs`; `histogram.rs`) all use it *(A5)*. `Develop::new` needs no `Renderer`; `Renderer::develop(doc)` only caches it.
- **Not a raw negative, no conversion.** `Develop` has no conversion part unless `doc.film.scan_type == RawNegative` and the conversion is on and set. For every scan that is **not a raw negative**, exports, previews, display tiles and histograms are byte for byte what stage 2 made, pinned by hashes recorded from the stage 2 code before any change (Task 5, *C4*). A raw negative with the conversion off or unset is the stage 2 negative view to within one 16-bit step (the stage 2 path went through Little CMS; this one goes through the f64 matrix).
- **A conversion drag never touches the tile cache, and a tone edit never rebuilds the conversion.** A conversion drag rebuilds the conversion tables (3 × 65,536 f64 entries) and re-runs the rows from cached scanner tiles (Task 5, `a_conversion_drag_makes_no_working_tiles`). Conversion plans are cached by the conversion alone, apart from tone (`a_tone_drag_builds_no_conversion_plan`, Task 5).
- **Auto sets numbers once.** Nothing about the conversion changes by itself after it is set: not on a reopen, not after a switch, not when the roll setting changes (design 7, decision #22d). **No answer from the worker replaces a choice the user made after asking** *(S3-P4)*: Auto's answer arrives while edits wait (Task 8), and a stale one is dropped.
- **The trim is set by hand only** (Ste, 28 November). Auto never trims. Auto, the histogram and the eyedroppers see the trim the user set, **except the film-base eyedropper**, which sees the whole scan (Task 11, *IH2-N8*); with no trim, Auto keeps the border it found out of its measurement without storing it.
- **Edits files are format 4.** An older build refuses a format 4 file as too new (seen in Task 2, not assumed). Every format 1, 2 and 3 file opens and saves as format 4, **keeping its tone** *(C5, A13)*. **Preset files are format 2 only when they hold a conversion or film-base group;** otherwise they are written as format 1, so the stage 2 build on the PC still reads them (Ste, 28 November, call C18). A format 2 preset is refused by an older build as too new.
- **Long scans** (Ste, 28 November). The longest scans are a strip of three 6 × 6 frames (the 120 holder) and a six-frame 35 mm strip: about 2½ to 3 times a 120 frame, roughly 750–900 MB as a 64 Bit HDRi RAW. Nothing in this stage assumes a frame's proportions or a border on every side. Auto reads a level chosen by the **short side** (Task 7), so a strip is read as finely as a frame. Both strips are generated and measured: the 120 strip (about 5,500 × 16,500) and the 35 mm strip with sprocket holes (about 29,000 × 3,000), in Tasks 7, 9 and 17 *(IH2-S2)*.
- Performance targets (design 13), on the Windows laptop: everything stage 2 met stays met; **opening a 120 64 Bit HDRi RAW frame to its first sharp converted view is under 6 s**, counted from the open to the first sharp frame drawn **with the conversion set** (the reduced level, Auto and the plan included, *B9*); **a conversion slider drag at fit view shows at least 15 updates a second (30 on the Mac), measured on the real drag path in the app**. **A three-frame 120 RAW strip:** peak memory under 2.5 GB (the design's limit, kept); its open-to-sharp time and drag rate are measured and reported against the frame's targets. A missed target is reported with the measured number, not relaxed. Timing checks run in release, by hand or in `redraw_bench`, never as assertions inside `cargo test` *(C8, A16)*.

## Review Focus

Inputs the design implies but its own examples don't show, most likely first. Each is pinned by a named test.

1. **Ste's existing format 3 edits files.** They open with no conversion set and save as format 4, **with their tone kept** in every version *(C5, A13)*. The raw sample's own edits file (saved while the raw was shown as a negative, with a master curve point) gets Auto once on its next open, because its conversion was never set; its curve is kept (Ste, call C16). → Task 2 `a_format_3_file_written_by_the_stage_2_code_opens_and_saves_as_format_4`; Task 8 `a_raw_negative_with_no_conversion_set_gets_auto_once`.
2. **A conversion section from elsewhere that makes no sense**: a base of 0 or 2, black above white, exposure 1e30, a white point the base can't reach, a trim outside the scan or of zero size. Refused while read; fixed by `make_valid` in the app. NaN can't be written in JSON, so it is tested on `validate()` directly and `1e39` (infinity in f32) in the files *(C-M1)*. → Task 2 `conversion_values_out_of_range_make_the_file_corrupt`, `a_trim_outside_the_scan_makes_the_file_corrupt`.
3. **The conversion's numbers end to end** *(S3-P1)*: mixed RGB scanner codes, near-cancelling matrix sums, then a strong master Levels black point at gamma 9.99: the f64 path rounded once equals an independent f64 evaluation of the whole chain rounded once, bit for bit; the reviewer's case `[25164, 24815, 57679]` is in the test. → Task 4 `conversion_matches_the_f64_chain`; Task 5 `develop_then_strong_levels_matches_the_f64_chain`.
4. **Pixels the maths divides by or takes the log of nothing, and pixels far past white**: 0, values brighter than the base, the base itself, 65,535, an opaque holder pixel, a dust speck. Always finite, between the floor below black and the ceiling above white, and never running backwards as the input rises. → Task 4 `conversion_is_finite_bounded_and_monotone_everywhere`.
5. **A dust speck in a resized export** *(A3, S3-P8)*: a frame with one opaque pixel, exported smaller (Lanczos) and stored as a preview: no white block or dark ring beyond the filter's reach. → Task 4 `an_opaque_pixel_resizes_without_a_block_or_ring`; Task 5 `a_speck_in_an_export_and_preview_stays_bounded` (JPEG blocks allowed for, *M2*); Task 6 `a_speck_on_a_trim_edge_stays_bounded`.
6. **Everything that is not a raw negative is unchanged**: hashes recorded from the stage 2 code at `71d216e`, before any rendering change, on both machines: display tiles, exports, histogram counts, stored previews *(C4)*. → Task 5 `no_conversion_leaves_every_stage_2_output_alone`.
7. **Screen and export disagree**: the same pixel of a converted raw negative comes out exactly the same through a display tile (Little CMS path) and through export. → Task 5 `screen_and_export_agree_with_a_conversion`.
8. **A conversion drag fills the cache, or a tone drag rebuilds the conversion**: a hundred conversion steps add no working tile; a hundred tone steps build no conversion plan. → Task 5 `a_conversion_drag_makes_no_working_tiles`, `a_tone_drag_builds_no_conversion_plan`.
9. **The Levels and Curves graphs on a converted negative** count the converted picture, not the negative *(A2, S3-P3)*. → Task 5 `the_levels_and_curves_graphs_count_the_positive`.
10. **A trim with every turn, off the 2ⁿ grid**: every output pixel is exactly one source pixel inside the trim at every level; at reduced levels the edges round inward, so no border pixel leaks in *(A6)*; the export, the stored preview and the histogram are of the trimmed picture; with no trim, nothing changes. → Task 6 `trim_and_turn_map_every_pixel_once`, `a_reduced_level_shows_no_border`, `the_export_and_preview_are_the_trimmed_picture`, `no_trim_changes_nothing`.
11. **A rescanned photo of another size** keeps edits whose trim no longer fits: made valid or dropped, saves still work, nothing panics *(C1)*. → Task 6 `keeping_edits_for_a_resized_scan_keeps_the_file_saveable`, `a_trim_past_the_scan_draws_without_panic`.
12. **Auto on frames it can't read well**: no border (as Ste's raw sample nearly is), an open (bare-light) holder, sprocket holes, a border on the long edges only with pictures running off the ends (Ste's double exposures and strips), a flat grey frame, pure black, 63 × 40 *(A10)*. Auto always gives a valid conversion, says how it got the base, never divides by nothing, and gives the same bits twice. → Task 7 `auto_recovers_a_known_negative`, `auto_reads_a_strip_with_border_on_the_long_edges_only`, `auto_reads_a_35mm_strip_with_sprocket_holes`, `auto_ignores_an_open_holder_and_sprocket_holes`, `auto_without_a_border_estimates_and_says_so`, `auto_on_a_flat_frame_is_valid`, `auto_gives_the_same_bits_twice`.
13. **Auto's answer arrives late** *(B2, B3, A9, S3-P4, R3)*: after a switch away and back (an old answer never ends a newer request's wait), after Undo, after Discard, after Start again, on a second version, with an error. Edits wait while it works; a stale answer is dropped; "Working out the conversion…" always ends. → Task 8 `a_late_auto_after_switching_away_and_back_is_dropped`, `edits_wait_while_auto_works`, `auto_failing_ends_the_wait`, and the rest of Task 8's list.
14. **Souped, redscaled or cross-processed film never gets Auto's alignment on open**, whether the tick came from the user or the folder's memory. → Task 8 `special_film_never_auto_converts_on_open`.
15. **Presets**: every format 1 preset still loads *(C3, B7)*; a film-stock preset carries no base and no trim; a film-base preset carries the base and where it came from; a tone-only preset is written as format 1; a preset file that is not one is listed as unusable. → Task 13 `a_format_1_preset_still_loads`, `a_film_stock_preset_has_no_base_or_trim`, `a_tone_only_preset_is_written_as_format_1`, `bad_preset_files_are_refused` (extended).
16. **The histogram after a conversion or trim change**: the Levels and Curves graphs stop being current and are redrawn; the histogram counts only what is inside the trim. → Task 10 `a_conversion_change_makes_the_graphs_stale`; Task 6 `histogram_counts_only_inside_the_trim`.
17. **Conversion eyedroppers at the extremes** (a black pixel, a pixel brighter than the base, a pixel equal to the base, the holder's opaque edge, a patch half dark and half light): always a valid conversion; a black or white point the maths can't reach is refused, changing nothing *(S3-P2)*; the base eyedropper reaches the border outside a trim *(B1, S3-P6)*; a sample that arrives after Esc or a switch makes no edit. → Task 11.
18. **A black-and-white raw negative** stays one channel from cache to export, and is written grey when asked. → Task 15 `a_bw_raw_negative_is_one_channel_everywhere`.
19. **A three-frame 120 RAW strip and a six-frame 35 mm strip** open, convert and export within the memory limit. → Tasks 9 and 17 (measured).
20. **A white point that rounds onto the read grid but can't be reached** *(R1)*, and **bare light from an open holder** *(R2)*: never valid, never stored as a measured base. → Task 2 `reachability_is_exact_not_on_the_read_grid`; Task 7 `auto_ignores_an_open_holder_and_sprocket_holes`.

## First milestone: a raw negative opens as a positive

Stage 2's pattern worked: the engine end to end, measured on the real drag path, before any panel. Tasks 1 to 9 deliver it:

- the Mac speed follow-up carried from stage 2 is settled first (Task 1), so the tone stage the conversion feeds is in its final form;
- the edits file holds the new settings (Tasks 2 and 3);
- the conversion maths, the one develop path and the trim exist in the engine, with every output of a scan that is not a raw negative unchanged (Tasks 4 to 6);
- Auto works out a conversion and runs once when a raw negative opens (Tasks 7 and 8);
- conversion redraw speed is measured on the real drag path, and made fast enough, before the panel is built (Task 9).

**Milestone check (end of Task 9):** on both machines, Ste:
1. opens a **copy** of `64_Bit_HDRi_RAW.tif` and sees a positive (untrimmed: the trim is by hand, from Task 12), in under 6 s on the laptop (a format 4 save opens read-only on `main`, so the milestone uses copies, *C13*);
2. ticks Souped on a copy and reopens it: no alignment, the notice says why;
3. exports and reopens;
4. says whether Auto alone looks like a fair starting point.

Billy reads the open-to-sharp time and the conversion drag rate (`redraw_bench`; the in-app `--debug` figure is Task 17's, as there is no panel yet, *B9*), and the peak memory and open time of a generated three-frame 120 RAW strip and a six-frame 35 mm strip. Problems found here are fixed before Task 10.

## File Structure

```
crates/pe-engine/src/
  convert/
    mod.rs          Conversion (the settings), BaseFrom, validate, make_valid, neutral, reachable_density
    reference.rs    the f64 reference, one channel at a time
    plan.rs         ConversionPlan: the three f64 tables and the f64 matrix; apply (rounds once), trace
    auto.rs         the border finder (internal), the film base, the percentiles; AutoResult
  develop.rs        Develop: Option<ConversionPlan> then Option<ToneStage>; apply, convert, apply_with_curves_input, trace
  geometry.rs       (modified) Trim; Placed (geometry at one pyramid level)
  render.rs         (modified) scanner tiles for raw negatives; the plan cache; develop(); every caller through it
  histogram.rs      (modified) converts first; counts inside the trim
  export.rs         (modified) through Develop; trimmed size
  input_profile.rs  (modified) raw negatives: identity linearizer, profile ignored; RawNegativeNotConverted goes
  doc.rs            (modified) FilmSetup ticks; EditDoc.conversion; same_*_input
  classify.rs       (modified) redscale and cross-processed from the folder
crates/pe-engine/src/history.rs    (modified) History::replace_start, History::replace_newest (Auto's answer; IH2-N6, IH2-S6)
crates/pe-color/src/transform.rs   (modified) ToWorking::matrix_of for a linear matrix profile
crates/pe-sidecar/src/{format.rs,migrate.rs}   (modified) format 4; the 3 → 4 arm; tone reset for formats 1–2 only; conversion and trim checks
crates/pe-sidecar/tests/data/format3_stage2.pedit   (new) written by the stage 2 code against pe_testkit::hdri_raw
crates/pe-testkit/src/lib.rs   (modified) generated negatives: holders, sprocket holes, strips
crates/pe-app/src/
  panels/
    conversion.rs   the Negative Conversion panel
    film_setup.rs   (modified) Redscale and Cross-processed; the profile picker hidden for raw negatives
  trim_tool.rs      the trim on the image: handles, Enter, Esc
  tools.rs          (modified) the conversion eyedroppers; samples through ToneTrace and ConversionTrace (IH2-N7)
  session.rs, photo_state.rs, session/presets.rs   (modified) Auto on open (edits wait); the roll setting; copy from previous
  export/folder_memory.rs   (modified) the roll setting, checked when read
  settings_presets.rs   (modified) Group::Conversion and Group::FilmBase; formats 1 and 2
  worker.rs         (modified) Job::Auto; samples carry scanner values
  before_after.rs, shortcuts.rs, notices.rs, app.rs, debug.rs   (modified)
  examples/redraw_bench.rs   (modified) conversion drags; open-to-sharp of a raw negative through a Session; the strip
crates/pe-engine/tests/
  convert.rs        engine conversion tests
  golden/           two new conversion golden files (the five existing ones untouched)
spikes/silverfast-benchmark/   the benchmark comparison (not a workspace member)
docs/superpowers/plans/2026-11-28-stage-3-handover.md (+ -PLAIN.md)   started in Task 1
```

---

### Task 1: The Mac speed follow-up (carried from stage 2)

The outside reviewer's letter of 28 November, after S2-FIN1. The Mac's `Lots.tif` five-tool drag is 28.6 a second against 30 (accepted, decision 164; stage 2 stays signed off). **Measure first; change nothing until the measurement says where the time goes. Time-boxed: if nothing bit-identical reaches 30 within the box, stop and give Ste the numbers.**

**Files:** `crates/pe-engine/src/tone/stage.rs`, `crates/pe-engine/src/render.rs`, `crates/pe-app/examples/redraw_bench.rs`; the stage 3 handover (new).

- [x] **Step 1:** Start `docs/superpowers/plans/2026-11-28-stage-3-handover.md` and its PLAIN version, copying the stage 2 handover's sections (state, decisions numbered from 199, Open items, On the PC). Record Ste's decisions of 28 November there (the calls, colour-only Auto, long scans). Add the warning *(C13)*: from Task 2, anything this build saves is format 4 and opens read-only on `main` and on the PC until the PC is on this branch; hand checks and the Drive round trip use copies. Commit: `docs: stage 3 handover`.
- [x] *(Not run: Task 1 closed at measurement, decision 199.)* **Step 2:** Profile the `Lots.tif` five-tool drag with Instruments (Time Profiler, `xctrace record --template 'Time Profiler' --launch -- target/release/examples/redraw_bench …`), release build with debug symbols (`CARGO_PROFILE_RELEASE_DEBUG=true`). Record where the time goes, by function, in the results file. No code change.
- [x] *(Not run: Task 1 closed at measurement, decision 199.)* **Step 3:** Try the row block size (decision 194's 64 pixels) at 32, 128 and 256. Keep a size only if the drag is quicker on three runs each, the output identical (hash of every display tile of the bench).
- [x] *(Not run: Task 1 closed at measurement, decision 199.)* **Step 4:** The letter's main suggestion: **while Levels is dragged, the balance and encode before it don't change.** Cache the encoded values at Levels' input for the tiles being drawn, so each drag step starts from Levels *(S3-P5, A8, B10, C11)*:
  - **Two levels of addressing** *(M1)*. A **generation key** holds everything before Levels: the scan's opening, the whole `Geometry` (turns, and from Task 6 the trim), `film`, the input profile, the balance, and from Task 5 the conversion. **Entries** inside a generation are addressed by `(level, TileId)`, so drawing tile B never evicts tile A.
  - **The generation's document fields come from one shared helper**, `EditDoc::before_levels_key()`, which `same_levels_input` also uses for its own fields (`film`, `input_profile`, `tone.balance`: `doc.rs:86-90`; it leaves geometry out on purpose, as a turn doesn't change what the histogram counts), so the two cannot drift apart. The cache adds the opening and the geometry *(IH2-N5)*.
  - **One generation is kept.** When a request's generation key differs, every entry is dropped before anything is drawn from the cache. There is no drag-end signal in the engine (`pacing.rs:166-171`), so lifetime is by generation, not by drag.
  - **Its bytes are charged** to the tile cache's byte budget, including entries borrowed by tiles still drawing; when the budget refuses, the uncached path is used (identical output).
  - Test first: `levels_drag_reuses_the_encoded_input` (over at least two tiles and two steps: the second step of a Levels-only drag encodes nothing; the tiles are byte-identical to the uncached path, compared by hash over a 20-step drag on every stage 2 test tone, *M1*); `a_change_before_levels_drops_the_reused_input` (mid-drag: a turn, a balance change, a profile change, a version switch, and at another zoom level; Task 5 adds a conversion change and Task 6 a trim change; each gives tiles identical to the uncached path, *IH2-S11, IH2-N5*).
- [x] *(Not run: Task 1 closed at measurement, decision 199.)* **Step 5:** Measure again (`redraw_bench`, three runs, on battery and on mains), **the full five-tool drag**, not Levels alone. Record before and after. If 30 is reached and every output is identical: decision 199, commit `perf(tone): reuse the encoded Levels input while Levels is dragged`. If not: record it, keep only what is identical and quicker, and put the numbers to Ste.
- [x] *(Not run: Task 1 closed at measurement, decision 199.)* **Step 6:** One Opus check of the change; fixes; push.

---

### Task 2: The edits file, format 4: film ticks, conversion and trim

**Files:** `crates/pe-engine/src/doc.rs`, `crates/pe-engine/src/convert/mod.rs` (new), `crates/pe-engine/src/geometry.rs`, `crates/pe-engine/tests/doc.rs` (`doc_json_shape_is_pinned`, *A14*), `crates/pe-sidecar/src/{format.rs,migrate.rs}`, `crates/pe-sidecar/tests/data/format3_stage2.pedit` (new), `crates/pe-sidecar/tests/` (including the tests that pin `FORMAT_VERSION == 3`, `sidecar.rs:1803`), `crates/pe-app/src/photo_state.rs` (`apply_edit`, *C2*).

The new settings, as stored:

```rust
// doc.rs
#[serde(default)] pub struct FilmSetup {
    pub scan_type: ScanType, pub film: FilmKind,
    pub souped: bool,
    pub redscale: bool,         // new (design 6.2, amended 27 November)
    pub cross_processed: bool,  // new
}
impl FilmSetup {
    /// Souped, redscaled or cross-processed: the film's colour is meant.
    /// No alignment by Auto on open; a notice says why (design 6.2, 7).
    pub fn colour_intended(&self) -> bool { self.souped || self.redscale || self.cross_processed }
}
pub struct EditDoc { /* as now */ pub conversion: Option<Conversion> }  // None: never worked out

// convert/mod.rs
#[serde(default)] pub struct Conversion {
    pub recipe: u8,                    // RECIPE (1): which curve and constants this was set with (C-M3, S3 "record a recipe")
    pub on: bool,                      // Off: the raw negative as the scanner recorded it (call C11)
    pub base: [f32; 3],                // the film base, linear scanner value per channel, BASE_MIN..=1.0 (grey: channel 0)
    pub base_from: BaseFrom,           // how the base was got (Ste, call C8; S3 "persist base provenance")
    pub shadows: [f32; 3],             // density above the base that becomes black (t = 0), per channel, 0.0..=DENSITY_MAX
    pub highlights: [f32; 3],          // density above the base that becomes white (t = 1), shadows + MIN_SPAN..=reachable
    pub shadow_balance: [f32; 3],      // -100..=100, 0; ±100 moves that channel's black point ±BALANCE_DENSITY
    pub highlight_balance: [f32; 3],   // -100..=100, 0
    pub exposure: f32,                 // stops, -3.0..=3.0, 0
    pub contrast: f32,                 // -100..=100, 0
}
/// Where the base came from. `Estimated` keeps the "base estimated" notice until the base is set another way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BaseFrom { #[default] Default, Border, Roll, Estimated, Picked, Preset }
pub const RECIPE: u8 = 1;
pub const BASE_MIN: f32 = 1.0e-4;      // 4 decades below full scale
pub const DENSITY_MAX: f32 = 4.0;
pub const MIN_SPAN: f32 = 0.05;
pub const BALANCE_DENSITY: f32 = 0.2;
pub const V_FLOOR: f64 = 0.5 / 65535.0;
impl Default for Conversion {
    /// Written by hand, not derived (C14, A14): on, recipe 1, base 1.0 (BaseFrom::Default),
    /// black 0.1 and white 2.0 in every channel, everything else 0. So `"conversion": {}` reads as valid.
    fn default() -> Self;
}
impl Conversion {
    /// Base kept (and its BaseFrom); black at 0.1 and white at 2.0 above it in every channel; nothing else (call C6);
    /// then make_valid, so it is valid even on a base too dense for a white of 2.0 (IH2-N4).
    pub fn neutral(base: [f32; 3], base_from: BaseFrom) -> Self;
    /// The densest value any input reaches for this base, in f64 from the stored f32 base, in Task 4's
    /// form: log10(base_c) − log10(V_FLOOR) (S3-P2, R1, IH2-M1).
    pub fn reachable_density(&self, c: usize) -> f64;
    /// recipe in 1..=RECIPE; every field finite and in range; per channel, with the balances applied,
    /// lo ≥ 0, hi − lo ≥ MIN_SPAN, compared on the read grid (1e-4 for the base, 1e-3 for densities, rounded
    /// as Tone's grid_steps are, never "must sit on the grid"). **Except reachability, which is exact** (R1,
    /// IH2-N1): the effective hi = highlights + balance, worked out in f64 from the stored f32 values exactly as
    /// Task 4 does, must be ≤ reachable_density(c), with no read-grid tolerance.
    /// A recipe above RECIPE is ConversionError::Newer: the sidecar reader treats it as "made by a newer
    /// version" (read-only), never as damaged (IH2-S8). Recipe 0 is invalid.
    pub fn validate(&self) -> Result<(), ConversionError>;
    /// Non-finite → that field's default; clamp; black kept MIN_SPAN under the white, balances included. Where
    /// the effective hi is past reachable_density, highlights is set to the largest f32 whose effective hi
    /// (with the balance) is at or below it (R1). Uses validate's own rules, so whatever validate accepts is
    /// returned unchanged, and make_valid twice is make_valid once (C14).
    pub fn make_valid(&mut self);
}

// geometry.rs
#[serde(default)] pub struct Geometry { pub quarter_turns: u8, pub trim: Option<Trim> }
/// The part of the scan kept, in level 0 source pixels (unturned), half-open. Set by hand only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trim { pub x0: u32, pub y0: u32, pub x1: u32, pub y1: u32 }
pub const MIN_TRIM_SIDE: u32 = 64;
impl Trim {
    /// Inside the scan; at least MIN_TRIM_SIDE each way.
    pub fn validate(&self, scan_w: u32, scan_h: u32) -> Result<(), TrimError>;
    /// The nearest valid trim, or None when none can exist (a side of the scan under 64) (B12, C9).
    pub fn make_valid(trim: Option<Trim>, scan_w: u32, scan_h: u32) -> Option<Trim>;
}
```

`EditDoc` keeps `PartialEq` (not `Eq`, R-C15). `Sidecar::validate` checks each version's trim against the fingerprint's own width and height (`fingerprint.rs:18-24`). When a scan is replaced and its edits are kept, Task 6 makes the trims fit the new scan *(C1)*.

**Migration** *(C5, A13)*. `read_older` today resets every older version's tone **after** its `match` (`migrate.rs:44-46`), so a `3 =>` arm added to that match would wipe the tone of every format 3 file. That reset moves inside the `1` and `2` arms. For formats 1, 2 and 3, the four new fields (`conversion`, `trim`, `redscale`, `cross_processed`) are reset to their defaults whatever the file holds under those names, as tone is for formats 1 and 2. **Decision 200** (against the stage 2 handover's "frozen shapes" rule): format 4 only *adds* fields, each with a default, and each is reset when an older format is read, so reading format 3 through the current shape is safe; the rule applies again whenever a format changes or removes an existing field.

`PhotoState::apply_edit` (`photo_state.rs:683`) calls `Conversion::make_valid` and `Trim::make_valid` (against the scan's size) next to `Tone::make_valid` *(C2)*.

- [x] **Step 1: The fixture** *(C6)*. On `main` (`71d216e`), a throwaway test writes `format3_stage2.pedit` with the stage 2 code, for the scan `pe_testkit::hdri_raw(160, 128)` (a raw negative, reproducible, at least 128 px each way so a trim can exist), with that scan's real fingerprint and whole-file hash, so the app opens it as a match, not as "fingerprint differs". Two versions, both with tone set (Levels, Curves points, saturation). Tasks 2 and 8 make the identical scan bytes. Record how it was made in the test's comment and in the handover (as `format2_stage1.pedit`; there is no `tests/data` README, *C-M6*).
- [x] **Step 2: The failing tests** (`crates/pe-sidecar/tests/format4.rs`):
  - `a_format_3_file_written_by_the_stage_2_code_opens_and_saves_as_format_4`: loads; in **both** versions `conversion` is `None`, `trim` is `None`, the three ticks are false, and the tone equals what the stage 2 code wrote; saved, it is format 4 and loads back equal.
  - `format_1_and_2_files_still_open` (the two existing fixtures and their `.bak`, through to format 4, tone default as before).
  - `new_fields_in_an_older_file_are_ignored`: a format 3 file carrying a `conversion` and a `trim` under those names reads with both `None`.
  - **The older build's refusal, seen, not assumed** (as stage 2's R-C13): after Step 4, in a worktree of `main` at `71d216e`, copy in a format 4 file written by the new code, run the stage 2 sidecar code against it, and record in the handover that it is refused as too new and the photo opens read-only (`photo_state.rs`, the "made by a newer version" path).
  - `conversion_values_out_of_range_make_the_file_corrupt`, in the file: base 0, base 2, `1e39` (infinity in f32) in each field, black above white, a span under `MIN_SPAN`, a white point past `reachable_density`, balance 1000, exposure 1e30, contrast −1e30, recipe 0. Each one alone. And `conversion_validate_refuses_nan`: `NaN` in each field, on `validate()` directly (JSON can't hold `NaN`, *C-M1*).
  - `a_trim_outside_the_scan_makes_the_file_corrupt`: x1 past the width, zero size, x0 > x1, a side under 64.
  - `make_valid_makes_every_conversion_valid`: 10,000 random conversions (fixed seed, from a small generator in the test: the workspace has no `rand`, *C-M7*; every field drawn from −1e6..1e6, `NaN` and infinities mixed in, bases down to `BASE_MIN`) pass `validate` after `make_valid`.
  - `make_valid_leaves_valid_values_alone` *(C14)*: values at the edges of `validate`'s tolerance on every field are unchanged by `make_valid`, and `make_valid` twice equals once.
  - `reachability_is_exact_not_on_the_read_grid` *(R1, IH2-N1)*: the reviewer's case (base `1e-4_f32`, black 0.1, white `1.1179_f32`, balances 0, whose white rounds to the same 0.001 cell as the reachable density 1.1175033 but lies past it) fails `validate`; `make_valid` pulls it in; then some input reaches `t ≥ 1`. The same near the bound with highlight balances of ±100, and after save and reopen.
  - `a_newer_recipe_opens_read_only` *(IH2-S8)*: a format 4 file with `recipe: 2` is "made by a newer version", not damaged; `recipe: 0` is damaged.
  - `neutral_is_valid_on_every_base`: `neutral` from `BASE_MIN` to 1.0 passes `validate` *(IH2-N4)*.
  - `an_empty_conversion_reads_as_the_default`: `"conversion": {}` reads as `Conversion::default()`, which is valid and on.
  - `trim_make_valid_gives_none_on_a_small_scan`: a 63 × 200 scan: `None`; a 64 × 64 scan: the whole scan.
  - `every_conversion_the_editor_can_make_is_valid`: the panel's own steps (Task 10's step sizes) at every extreme.
  - `an_edit_makes_the_conversion_and_trim_valid` (`crates/pe-app/tests/`, *C2*): `apply_edit` with base 0 and a trim past the scan gives a document every save accepts.
  - `doc_json_shape_is_pinned` and the `FORMAT_VERSION` tests updated to format 4.
- [x] **Step 3:** Run them: FAIL (the fields don't exist).
- [x] **Step 4:** Implement: the fields, `FORMAT_VERSION = 4`, the 3 → 4 arm in `migrate.rs` with the tone reset moved inside arms 1 and 2 and the four new fields reset for 1 to 3; decision 200 in the handover; the checks in the reader (bounded as before: the conversion's arrays are fixed-size, so nothing grows); `apply_edit`.
- [x] **Step 5:** PASS; the four gates; golden files unchanged. Commit: `feat(sidecar): edits files format 4 (film ticks, conversion, trim)`.

---

### Task 3: Redscale and Cross-processed in the app

**Files:** `crates/pe-engine/src/classify.rs`, `crates/pe-app/src/panels/film_setup.rs`, `crates/pe-app/src/session.rs` (`remember_film`), `crates/pe-app/src/notices.rs`, `crates/pe-app/src/app/top_bar.rs`, `crates/pe-app/tests/remembered_film.rs`.

- [x] **Step 1: Failing tests.**
  - `classify` takes `redscale` and `cross_processed` from the folder default as it takes `souped` (`classify_takes_every_tick_from_the_folder`).
  - `remember_film` writes the folder memory when any of the three ticks, or the film, changes (`ticking_redscale_is_remembered_for_the_folder`, `ticking_cross_processed_is_remembered_for_the_folder`). Today it compares only `film` and `souped` (`session.rs` about line 1800).
  - **The notice** *(B11)*. Today `p.notice` is one `pe_engine::Notice` from profile resolution and `notice_text` returns fixed text; Souped is a separate badge built as text (`SOUPED_TEXT`, `top_bar.rs:175-179`). A souped raw scan needs a profile notice and the new one at once, and the new one's words depend on the ticks, so it is **a session-owned badge built as a `String`**, like Souped's, not a `pe_engine::Notice` variant: `colour_kept_text(&FilmSetup) -> Option<String>` ("Souped and redscaled: colour kept as shot, no automatic correction"). It replaces the Souped badge. `notice_names_every_tick`; `a_profile_notice_and_the_colour_kept_badge_show_together`.
  - The panel offers the three ticks side by side; more than one can be ticked (`film_setup_offers_three_ticks`).
- [x] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): Redscale and Cross-processed ticks (design 6.2, amended 27 November)`.

---

### Task 4: The conversion maths

**Files:** `crates/pe-engine/src/convert/{reference.rs,plan.rs}` (new), `crates/pe-color/src/transform.rs`, `crates/pe-engine/tests/convert.rs` (new).

For one channel `c`, from a linear scanner value `v` (0..=1) to a linear positive value, in f64 (recipe 1):

```
v'  = max(v, V_FLOOR)                         V_FLOOR = 0.5 / 65535 (half the smallest step: 0 stays finite)
d   = log10(base_c) − log10(v')               density above the base; below 0 where the pixel is brighter than the base.
                                              Written as a difference of two logs, base_c and v' each from their f32 values
                                              in f64, so the tables, trace and reachable_density use one form, bit for bit (IH2-M1)
lo  = shadows_c    + shadow_balance_c    / 100 × BALANCE_DENSITY
hi  = highlights_c + highlight_balance_c / 100 × BALANCE_DENSITY      (make_valid: hi − lo ≥ MIN_SPAN, hi ≤ reachable_density)
t   = (d − lo) / (hi − lo)                    0 is the black point, 1 the white point (before contrast and exposure)
k   = 2^(contrast / 50)
u   = clamp(0.5 + (t − 0.5) × k, U_MIN, U_MAX)        contrast about the middle density (Ste, call C3); U_MIN = −2, U_MAX = 6
P(u) = (10^(RANGE × (u − 1)) − 10^(−RANGE)) / (1 − 10^(−RANGE))      for u ≤ 1: a straight line in log exposure, soft toe into black
P(u) = 1 + HEADROOM × (1 − exp(−S × (u − 1) / HEADROOM))             for u > 1: the shoulder; S = RANGE × ln 10 / (1 − 10^(−RANGE)) = P'(1)
L   = P(u) × 2^exposure                       RANGE = 2.0 decades, HEADROOM = 1.0 (one stop above white): call C3
```

What this gives, each pinned by a test:
- **The ends** (contrast 0): `t = 0` gives exactly 0 and `t = 1` gives exactly `2^exposure` (the shoulder starts at exactly `u = 1`, with the same value and slope as the line). The Black and White eyedroppers set these pre-contrast, pre-exposure ends (`t = 0`, `t = 1`, Task 11, *S3-P2*).
- **The middle stays put** (Ste, 28 November; *A12*, reviewer's C3): `t = 0.5` gives `P(0.5) × 2^exposure` at every contrast; contrast spreads the tones away from it, past black into the toe and past white into the shoulder.
- **Bounded** *(A3, S3-P8)*: below black `P` never goes under `−10^(−RANGE) / (1 − 10^(−RANGE))` (about −0.0101); above white it never reaches `1 + HEADROOM`. So `L` lies inside `(−0.0102, 2) × 2^exposure` for every input and every valid conversion, and an opaque holder pixel or a dust speck (density far above the white point) becomes at most two times white, not thousands: a resized export has no white block or dark ring, and the stored preview is clean. This bounds the conversion only; stage 2's working space stays unclamped.
- **Rises with density:** `L` never falls as `v`'s density rises; it rises strictly while `u` is inside its clamp (rounded outputs can repeat at adjacent codes; they never go backwards).
- `RANGE`, `HEADROOM` and the pivot are tuned on the benchmark frame (Task 16). Until the merge they can change freely; after it, a change that alters how saved edits look is a new `RECIPE`, and recipe 1 keeps rendering as it did *(C-M3)*.

**Reachable ends** *(S3-P2)*. The densest any input gets is `reachable_density(c) = log10(base_c) − log10(V_FLOOR)`: with a base of 1e-4 that is about 1.12, so a white point of 2.0 could never be met (the reviewer's case: input 0 gives 0.109, not 1). `make_valid` keeps `hi ≤ reachable_density(c)` and `validate` refuses beyond it, **exactly, not on the read grid** (Task 2, *R1*), so every valid conversion's white point is met by some input. An eyedropper that would need an end outside what is valid is refused (Task 11).

The three channels' `L` are then taken as **linear Adobe RGB** (call C2, as for raw slides: a chosen rendering of the positive, not a claim that the scanner's dyes are Adobe RGB) and multiplied into the working space by the matrix that `ToWorking::new(&IccProfile::linear_adobe_rgb(), Ch::Rgb)` applies. New in `pe-color`: `ToWorking::matrix_of(profile) -> Option<[[f64; 3]; 3]>`, read off the transform from the three unit inputs (the coefficients are as exact as Little CMS gives them, held in f64); `None` unless the profile is a linear matrix profile. A grey raw negative's one `L` is linear grey: no matrix.

**Where the rounding happens** *(S3-P1, A11)*. One place only: the conversion's output.

```rust
pub struct ConversionPlan { tables: [Box<[f64; 65536]>; 3] /* one for grey */, matrix: Option<[[f64; 3]; 3]>, channels: u8 }
impl ConversionPlan {
    pub fn new(conv: &Conversion, channels: u8) -> Option<Arc<Self>>;   // None when !conv.on
    /// Scanner values from cached tiles to working values: each channel's f64 table entry, the matrix
    /// in f64 (row · column, summed left to right), then **rounded to f32 once**.
    pub fn apply(&self, scanner: &[f32], working: &mut [f32]);
    /// For one value that may lie between steps (an averaged base sample): the reference in f64, then the
    /// same f64 matrix, rounded once. { scanner, density, t, u, out }
    pub fn trace(&self, scanner: &[f32]) -> ConversionTrace;
}
#[doc(hidden)] pub fn reference_channel(conv: &Conversion, c: usize, v: f64) -> f64;
```

**The tables.** Entry `k` is `reference_channel(conv, c, (k as f32 / 65535.0) as f64)`: the reference at **exactly the f32 value the cache holds** for step `k` (Task 5), so a lookup is the reference at its input with no rounding at all. Three f64 tables are 1.5 MiB (the reviewer's figure); the plan cache keeps two, and a third can be alive in tiles still drawing during a drag: up to 4.5 MiB, counted in Task 9's peak memory. A 16-bit raw negative's samples are whole numbers 0..=65535 at level 0, and the reduced levels of a linear scan are averaged as whole numbers and stored as whole numbers (`linearize.rs`: "integers are averaged directly"; `pyramid.rs`), and from Task 5 every raw negative uses the identity linearizer. So `apply` only ever sees the 65,536 values the tables were made for. The index is `k = (x × 65535).round()`; debug builds check `(k as f32 / 65535.0).to_bits() == x.to_bits()` *(A15)*. An 8-bit raw negative (none is known) is cached on the same grid as `k × 257`. Anything off the grid (an averaged base sample) goes through `trace`.

**Building a plan** *(A1, S3-P7, A18)*: on the calling thread, **sequentially**, with **no lock held**; `LOG_V[k] = log10(max((k as f32 / 65535.0) as f64, V_FLOOR))` for every `k` is a table made once for the process (so `LOG_V[0] = log10(V_FLOOR)`), and each entry is `log10(base_c) − LOG_V[k]`, exactly the reference's form (*IH2-M1*), and one power: about 200,000 powers per plan. `trace` uses the same form for a value off the grid. Task 5 publishes plans with a checked insert.

- [x] **Step 1: Failing tests** (`crates/pe-engine/tests/convert.rs`):
  - `the_formula_by_hand`: eight hand-worked values (the working in the test's comments), for colour and grey, at contrast −100, 0 and 100 and exposure −3, 0 and 3, through `reference_channel`, to 1e-12. This is what checks the maths.
  - `the_table_indexes_the_reference`: for 40 conversions (every field at its ends and middle, grey and colour, a base of `BASE_MIN`), all 65,536 inputs of every channel: the table entry equals `reference_channel` at `k as f32 / 65535.0`, bit for bit. (This checks indexing; `the_formula_by_hand` checks the maths, *A11*.)
  - `conversion_matches_the_f64_chain` *(S3-P1)*: the reviewer's codes `[25164, 24815, 57679]` (base 1, shadows 0.1, highlights 2, the rest 0) and 10,000 triples (fixed seed: random, near-cancelling matrix sums, and every channel at 0, the base and 65,535): `ConversionPlan::apply` equals the f64 references times the f64 matrix, summed in the same order, rounded once, bit for bit. (The half through `Develop` and a strong Levels is Task 5's, as it needs `Develop`, *IH2-S4*.)
  - `conversion_is_finite_bounded_and_monotone_everywhere`: every input of every one of the 40 conversions: finite; inside `(−0.0102, 2) × 2^exposure` before the matrix; non-decreasing in `v`'s density.
  - `the_ends_land_where_they_should`: for conversions whose ends are reachable (`v ≥ V_FLOOR`), contrast 0: `v = base × 10^(−lo)` gives 0 and `v = base × 10^(−hi)` gives `2^exposure`, at exposure −3, 0 and 3; `t = 0.5` gives `P(0.5) × 2^exposure` at contrast −100, 0 and 100; checked in f64 to 1e-12.
  - `every_valid_white_point_is_reached`: bases from `BASE_MIN` up, with `make_valid`, and the reviewer's read-grid case (Task 2, *R1*): some input reaches `t ≥ 1` in every channel.
  - `an_opaque_pixel_resizes_without_a_block_or_ring` *(A3, S3-P8, M2)*: a 64-pixel row converted from a mid-grey negative with one pixel at code 0, through stage 1's `Resizer` to 32, on the **linear resized values** (before any encoding): every output is within `[−0.05, 2.1] × 2^exposure`, and outputs more than the filter's reach from the speck equal those of the row without it, exactly. The same with tone set (a strong master Levels and a Curve). (The export and stored-preview halves are Task 5's, *IH2-S4*.)
  - `the_matrix_is_the_profile`: `matrix_of(linear_adobe_rgb)` times 1,000 random triples equals `ToWorking::apply_u16` on them within 1e-6; `matrix_of(srgb)` is `None`.
  - `the_plan_is_small`: three tables, 1.5 MiB. `the_plan_is_quick_to_build` (under 10 ms on the Mac) is `#[ignore = "timing: run by hand in release"]`, as the repo's other timings are (`pe-app/tests/persistence.rs:2021`) *(C8, A16)*; Task 9 measures it on both machines.
  - `off_is_no_plan`: `ConversionPlan::new` with `on: false` is `None`.
- [x] **Step 2:** FAIL. **Step 3:** Implement `reference.rs` (the f64 formula, nothing else), `plan.rs` (the tables from it, built sequentially, `LOG_V` once), `matrix_of`. **Step 4:** PASS; gates. Commit: `feat(engine): the negative conversion maths, f64 to one rounding`. **Step 5:** One Opus check (the formula against the hand-worked values; the rounding boundary); fixes; push.

---

### Task 5: Scanner tiles and one develop path

**Files:** `crates/pe-engine/src/develop.rs` (new), `crates/pe-engine/src/render.rs`, `crates/pe-engine/src/histogram.rs`, `crates/pe-engine/src/export.rs`, `crates/pe-engine/src/input_profile.rs`, `crates/pe-engine/src/doc.rs` (`same_levels_input`, `same_curves_input`, *C-M4*), `crates/pe-app/src/{disk_writer.rs,save_queue.rs}` (`PreviewSource`), `crates/pe-app/src/worker.rs` (the linearizer for raw negatives), `crates/pe-engine/tests/{convert.rs,golden.rs,samples.rs,doc.rs}`.

Today a raw negative's working tile is its scanner values through linear Adobe RGB into ProPhoto (`input_profile.rs` line 52), cached under the profile's hash. The conversion works per **dye** channel, so it must come before any matrix. From this task:

- **What the cache holds for a raw negative:** its scanner values, `k as f32 / 65535.0` (`k × 257` likewise for 8 bits), no colour transform, under `CacheKey { input: SCANNER_LINEAR, .. }` (a fixed hash no profile can have). For every other scan, the cache is as it was.
- **A raw negative's input profile is ignored** *(A4, C12)*. Its pyramid is always built with `Linearizer::identity()` (`worker.rs:1514, 1724`), whatever profile is embedded or chosen, and a bad embedded profile never fails its tiles (`render.rs:563, 685`). The profile picker is hidden for raw negatives (Task 10); a stored choice is kept in the file but has no effect while the scan is a raw negative. A scan the user marks "Raw negative" in Film Setup is taken as linear scanner data, as the design takes every raw scan. **Decision 201** (against the reviewer's C2 note, *IH2-S9*): this is allowed, but when the scan lacks SilverFast's raw markers (`Negative=Yes`, `Gamma=1`), the top bar says "This scan isn't marked as a linear raw scan: the conversion treats it as one, so colours may be off"; the classifier itself is unchanged, so nothing is ever treated as raw without the user's say; `tests/doc.rs`'s table (Adobe RGB on a `RawNegative`, lines 141-147) changes to say so, with a row for a developed scan marked raw negative.
- **What runs per row:** `Develop::apply`: the conversion (when there is one, rounded once, Task 4), then the tone stage (when there is one). The tone stage is unchanged.
- **The conversion off, or not yet set** (a raw negative before Auto, or with the panel's switch off): the raw negative as stage 2 showed it, by the same scanner tiles and the f64 matrix alone (no tables), rounded once, then tone as usual. The same picture as stage 2's to within one 16-bit step (`the_negative_view_is_as_before`). Off means "the negative, with the tone tools still on"; the export of a photo with the conversion off is that picture (reviewer's C11).

```rust
pub struct Develop { conversion: Option<Arc<ConversionPlan>>, matrix_only: Option<[[f64; 3]; 3]>, tone: Option<Arc<ToneStage>>, in_channels: u8 }
impl Develop {
    /// Needs no Renderer (A5): render_preview, a free function, builds or is given one.
    pub fn new(conversion: Option<Arc<ConversionPlan>>, matrix_only: Option<[[f64; 3]; 3]>, tone: Option<Arc<ToneStage>>, in_channels: u8) -> Self;
    pub fn apply(&self, cached: &[f32], out: &mut [f32]);                     // in_channels in, out_channels() out
    /// The conversion (or matrix) alone: cached values to working values, rounded once (A2, S3-P3).
    pub fn convert(&self, cached: &[f32], working: &mut [f32]);
    /// As ToneStage::apply_with_curves_input, after convert: the histogram's Curves-input product.
    pub fn apply_with_curves_input(&self, cached: &[f32], out: &mut [f32], curves_input: &mut [f32]);
    pub fn trace(&self, working_mean: &[f32]) -> ToneTrace;                   // tone eyedroppers: the mean of converted pixels
    pub fn trace_scanner(&self, scanner_mean: &[f32]) -> Option<ConversionTrace>;   // the base, black and white eyedroppers
    pub fn out_channels(&self) -> u8;
    pub fn is_identity(&self) -> bool;
}
impl Renderer {
    /// The develop for `doc` on this scan; the last two kept, as tone stages are (B2).
    pub fn develop(&self, doc: &EditDoc) -> Arc<Develop>;
    /// The conversion plan for (conversion, channels, matrix), cached on its own, apart from tone: the
    /// last two kept. A tone edit never rebuilds a plan (S3 "reuse conversion plans independently of tone").
    fn conversion_plan(&self, conv: &Conversion, channels: u8) -> Option<Arc<ConversionPlan>>;
}
```

**Locks** *(A1, S3-P7, IH2-S5)*. `conversion_plan` and `develop` look in their cache under the lock. On a miss, the first thread puts in an **in-flight slot**, `Arc<OnceLock<Arc<ConversionPlan>>>`, keyed like the entry, and releases the lock; it then builds with **no lock held** (Task 4: sequential, no rayon) and fills the slot. Any other thread wanting the same plan finds the slot, releases the lock and waits on the `OnceLock` (a plain blocking wait, no rayon, so no tile job is picked up while waiting and nothing can deadlock). So each plan is built once, not once per drawing thread, which matters for the laptop's 15 a second. The cache keeps two finished plans; a slot whose builder fails is removed and the next asker builds. Builds are counted (not inserts) for the tests.

**Two sample products** *(S3-P3, A19)*. Averaging scanner values and then converting is not the average of the converted picture (the reviewer's 5 × 5 patch: 0.0115 against 0.520). So `Renderer::sample` gives both:
- **for the base, black and white eyedroppers:** the mean of the scanner values over the square, and its `trace_scanner` (conversion diagnostics in f64);
- **for stage 2's Levels, Curves and Balance eyedroppers:** each pixel of the square converted (`convert`), those working values averaged, then the tone trace, as stage 2 averaged working pixels. Never final, tone-encoded display values.

**The histogram** *(A2)*. `count_histograms` runs `convert` first, then exactly what it does today on the converted values: `levels_input` is the converted values times `gains_before_levels`, `curves_input` comes from `apply_with_curves_input`, the final histogram from `apply`. `same_levels_input` and `same_curves_input` also compare `conversion` and `geometry.trim` from this task, not Task 10 (they change pixels from here on, *C-M4*).

**The stored preview** *(A5)*. `render_preview` takes a `&Develop`; `PreviewSource` (`disk_writer.rs:110-112`, `save_queue.rs:43-45`) gives scanner values for a raw negative.

`display_tile_and_path_with`, `sample`, `render_preview`, `count_histograms` and `export` use `Develop`. `tone_stage` stays as `Develop`'s tone part and for Task 1's cache.

- [x] **Step 0: The baseline, recorded first** *(C4)*. Before any rendering change, in a temporary worktree of `main` at `71d216e`: record, for a raw positive (`pe_testkit::hdri_raw` as a slide), a developed 8-bit scan, a developed 16-bit scan, a grey scan and every stage 2 tone case of `golden.rs`, the hash of every display tile at every level, of the 16-bit and 8-bit exports, of the histogram counts and of the stored preview; dev and release; into `crates/pe-engine/tests/data/stage2_hashes_{macos,windows}.txt`. The Mac's now; **the PC's as a PC step in the handover, before this task's code is pushed** (an empty table for a system fails, `golden.rs:805`). Commit: `test(engine): stage 2 output hashes, recorded from the stage 2 code`.
- [x] **Step 1: Failing tests.**
  - `no_conversion_leaves_every_stage_2_output_alone`: every hash of Step 0 is equal (the identity hashes, the five golden files and the existing tests stay as well).
  - `a_raw_negatives_cached_values_are_whole_steps`: every value `x` of every cached tile of a generated 16-bit raw negative, at every level, with an Adobe RGB profile embedded and with sRGB chosen: `k = (x × 65535).round()` gives `(k as f32 / 65535.0).to_bits() == x.to_bits()` *(A15, C12)*.
  - `a_raw_negative_ignores_its_profile`: the same tiles with no profile, an embedded Adobe RGB, a chosen sRGB and an unusable embedded profile.
  - `screen_and_export_agree_with_a_conversion`: a generated raw negative with a conversion and tone set; on the Little CMS screen path (S2-M5), the display tile's pixels equal the export's 8-bit pixels at the same places, byte for byte.
  - `a_conversion_drag_makes_no_working_tiles`: draw the visible tiles once; then 100 conversion steps (exposure −3 to 3), each drawing every visible tile: `working_tiles_made` stays where it was.
  - `a_tone_drag_builds_no_conversion_plan`: 100 Levels steps with the conversion unchanged: the build count stays at one.
  - `a_plan_is_built_once_for_many_tiles` *(IH2-S5)*: 64 tiles drawn at once after one conversion change, on four threads: one build.
  - `develop_then_strong_levels_matches_the_f64_chain` *(S3-P1; moved from Task 4, IH2-S4)*: for Task 4's codes and triples, through stage 2's `ToneStage` with the reviewer's master Levels (black 0.0028569675050675869, gamma 9.99), with a nonidentity tone and with none: `Develop`'s output equals the tone stage on the once-rounded conversion, bit for bit.
  - `a_speck_in_an_export_and_preview_stays_bounded` *(S3-P8, M2; moved from Task 4, IH2-S4)*: a generated frame with one opaque pixel, tone neutral and tone set. A **16-bit TIFF** export at half size: every value within the filter's reach of the speck inside the bound, and every value outside it equal to the speck-free export, exactly. A **JPEG** export at half size and the stored preview: compared with the speck-free ones, differences are allowed only within the filter's reach widened to whole 16 × 16 JPEG blocks (the encoder's DCT and chroma blocks), elsewhere within 2 levels; inside, no pixel past the bound's 8-bit value (no white block, no dark ring).
  - `a_change_before_levels_drops_the_reused_input` (Task 1's test) gains a conversion change *(IH2-N5)*.
  - `a_scan_marked_raw_by_hand_says_so` *(IH2-S9)*: a developed scan set to "Raw negative" shows the notice; the SilverFast raw sample doesn't.
  - `many_tiles_during_a_conversion_drag_on_a_small_pool`: a two-thread tile pool, 64 tiles at once, 50 conversion changes: every tile finishes (a deadlock fails the test by a 30 s deadline, as `display.rs`'s deadlines do) *(A1)*.
  - `the_negative_view_is_as_before`.
  - `the_levels_and_curves_graphs_count_the_positive` *(A2)*: on a converted raw negative, `levels_input` equals the histogram of the converted, balanced values, and `curves_input` that of `apply_with_curves_input`'s product; the expected bins worked out in the test.
  - `a_tone_eyedropper_averages_the_positive` *(S3-P3)*: the reviewer's patch (12 pixels at 52056, 13 at 655): a Levels sample's working mean equals the mean of the 25 converted pixels; a base sample's scanner mean equals the mean of the 25 scanner values. Also at a tile edge, turned, and after a conversion change.
  - `samples.rs`: `64_Bit_HDRi_RAW.tif` still opens and classifies as `RawNegative`; its notice changes in Task 8 (until then, the old one).
- [x] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; release golden and samples; `git diff --exit-code crates/pe-engine/tests/golden/`. Commit: `feat(engine): raw negatives cached as scanned; one develop path for every output`.
- [x] **Step 5:** One Opus check (the five call sites, the cache key, the grid, the locks, the two sample products). Fixes; push.

---

### Task 6: The trim in the geometry

**Files:** `crates/pe-engine/src/geometry.rs`, `render.rs`, `histogram.rs`, `export.rs`; `crates/pe-app/src/view/viewer.rs`, `export/window.rs`, `worker.rs`, `tools.rs`, `photo_state.rs` (a replaced scan's trims, *C1*); `crates/pe-app/examples/redraw_bench.rs`; the tests that build `Geometry { .. }` (21 literals) or call the three functions (`pe-engine/tests/doc.rs:397-441`, `tests/export.rs:407`) *(A17)*.

`Geometry::output_size`, `source_of` and `output_of` take one level's width and height and know nothing of levels. A trim is in level 0 pixels, so it needs the level. New:

```rust
/// The geometry as it lies at one pyramid level: the trim mapped to the level, then the turn.
pub struct Placed { trim: (u32, u32, u32, u32) /* at this level */, turns: u8, origin_offset: (u32, u32) }
impl Geometry {
    /// `level0`: the scan's size; `level`: the level's number and size.
    pub fn placed(&self, level0: (u32, u32), level: u8, size: (u32, u32)) -> Placed;
}
impl Placed {
    pub fn output_size(&self) -> (u32, u32);
    pub fn source_of(&self, x: u32, y: u32) -> (u32, u32);   // in the level's own pixels
    pub fn output_of(&self, x: u32, y: u32) -> Option<(u32, u32)>;  // None outside the trim
    /// Level 0 pixels between the trim's corner and this level's first kept pixel's corner
    /// (x0' × 2ⁿ − x0), so the viewer lines a level-n tile up with level 0 when the sharp level arrives (A17).
    pub fn origin_offset(&self) -> (u32, u32);
}
```

**Rounding at a reduced level** *(A6)*: **inward**: `ceil(x0 / 2ⁿ)`, `ceil(y0 / 2ⁿ)`, `floor(x1 / 2ⁿ)`, `floor(y1 / 2ⁿ)`, so a reduced level never holds a pixel that averages border with picture (after the conversion the base goes to black or below, so such a pixel would be a dark line at fit view, in the stored preview and in the histogram's clipped count). Where inward would leave no pixel on a side (a 64-pixel trim at a deep level), that side rounds outward to keep one pixel. Clamped to the level's size; a trim past the scan never panics (an empty result is "no trim").

Every production caller of the three old functions moves to `placed`: six `source_of` calls (`render.rs:492, 577, 578, 605, 736`; `viewer.rs:169`), `output_size` in `render.rs`, `export.rs`, `viewer.rs`, `export/window.rs`, `worker.rs`, `redraw_bench.rs`, and `click_on_image`, which works out the level size by hand today (`viewer.rs:168-171`). The three old functions stay public, documented as the untrimmed case, for the tests that call them; `Geometry` literals in tests gain `trim: None`. The histogram counts only the kept part; the stored preview and the export are of the kept part; the export window's size line shows the kept size.

**For which scans** (call C5, amended 28 November): a trim is set **by hand** on raw negatives and raw positives; Auto never sets one. A developed scan never has one (free cropping is stage 7); Task 8 says what happens to a trim when the scan type changes.

**A replaced scan** *(C1)*. When a scan's fingerprint changes and the user keeps the edits (*Keep edits*, *Use them*: `photo_state.rs:815-850`), every version's trim goes through `Trim::make_valid` against the new scan's size (or becomes `None`) in the same step, so the new fingerprint and its trims always agree and every save is accepted. Until the user answers, a trim drawn on a scan it doesn't fit is clamped by `Placed` and never panics.

- [x] **Step 1: Failing tests.**
  - `no_trim_changes_nothing`: for 40 sizes (every size from 1 × 1 to 9 × 9, plus a few up to 23,651 wide), each turn and each level, `placed` with no trim gives what the old functions gave: every pixel for the small sizes, the four corners, the edges and 1,000 seeded pixels for the large ones *(C8, A16)*; and Task 5's hashes are unchanged.
  - `trim_and_turn_map_every_pixel_once`: for random trims and every turn and level, every output pixel's source lies inside the level's trim, no two output pixels share a source, and `output_of(source_of(p)) == Some(p)`.
  - `a_reduced_level_shows_no_border` *(A6)*: a trim with `x0 mod 2ⁿ ≠ 0` on every side; at every level, no output pixel's source square at level 0 reaches outside the trim, except a side kept at one pixel.
  - `the_export_and_preview_are_the_trimmed_picture`: a **16-bit TIFF** export at original size (no dither, no resize: 8-bit dither is keyed on output position, `quantize.rs`, so 8-bit can't match, *A7*) of a trimmed, turned generated scan equals the same rectangle cut from the untrimmed one, byte for byte; the stored preview's size is the trimmed size, scaled.
  - `histogram_counts_only_inside_the_trim`: a scan whose border is pure red and whose inside is pure grey has no red in its histogram once trimmed, with the trim off the 2ⁿ grid, at the fit level.
  - `a_sample_is_inside_the_trim`: a tone eyedropper square at the trimmed picture's edge reads only kept pixels, at level 0 and at a reduced level. (The base eyedropper is the exception: Task 11.)
  - `the_viewer_lines_up_levels_with_a_trim`: with an off-grid trim, a feature's screen position is the same within half a screen pixel at every level.
  - `keeping_edits_for_a_resized_scan_keeps_the_file_saveable` and `a_trim_past_the_scan_draws_without_panic` *(C1)*.
  - `a_speck_on_a_trim_edge_stays_bounded` *(S3-P8, IH2-S11)*: an opaque pixel on, and one pixel inside, each trim edge, tone neutral and tone set: the 16-bit export and the stored preview stay inside the bound, as in Task 5's speck test.
  - `a_change_before_levels_drops_the_reused_input` (Task 1's test) gains a trim change *(IH2-N5)*.
- [x] **Step 2:** FAIL. **Step 3:** Implement; move every caller. **Step 4:** PASS; release golden and samples unchanged. Commit: `feat(engine): the film-border trim in the geometry`. **Step 5:** One Opus check; fixes; push.

---

### Task 7: Auto (colour only)

**Files:** `crates/pe-engine/src/convert/auto.rs` (new), `crates/pe-engine/src/render.rs` (`Renderer::auto_conversion`), `crates/pe-engine/tests/convert.rs`, `crates/pe-testkit/src/lib.rs` (generated negatives).

**Ste, 28 November: Auto does colour only and never trims** — Ste trims by hand, as he does in SilverFast today instead of its automatic frame. His double exposures overlap frames, and he extends 120 frames on purpose, so a scan often has border along its long edges only and picture running off its ends; where his picture ends is his choice. Auto still **finds** the film border, but only to read the film base from it and to keep the border and holder out of its measurement; nothing it finds is stored.

```rust
pub struct AutoResult {
    pub conversion: Conversion,          // valid; base_from says how the base was got
    pub measured: Rect,                  // the measured area, level 0 source pixels (the hand trim, or the frame less holder and border)
    pub median_transmission: [f32; 3],   // the measured area's 50th percentile of transmission: the base eyedropper's check (Task 11, IH2-S7, B14)
}
/// What is asked (IH2-S7): the first Auto on open; Auto pressed again (keeps exposure, contrast, balances);
/// Detect (the base only: the result is the current conversion with only its base and base_from changed).
pub enum AutoMode { Start, Again, DetectBase }
impl Renderer {
    /// On the worker. `roll_base`: the roll setting's base, if Ste set one for this folder (Task 8, call C6).
    /// `align`: false for souped, redscaled or cross-processed film: the base only, the rest neutral (call C6).
    /// `current`: the photo's conversion, needed by Again and DetectBase (Ste, call C11).
    pub fn auto_conversion(&self, doc: &EditDoc, mode: AutoMode, roll_base: Option<[f32; 3]>, align: bool, current: Option<&Conversion>) -> Result<AutoResult, EngineError>;
}
```

**0. The level.** The smallest pyramid level whose **short** side is at least 1,000 pixels (level 0 if the scan's short side is smaller), so a three-frame strip is read as finely across its width as a single frame. Everything below is gathered by streaming that level's tiles into integer sums and 4,096-bin histograms, in a fixed order, so Auto gives the same bits every run and on any number of threads *(A10, C-M8)*. Per-line statistics (step 1) use **256 bins of `u32` per channel per line**: about 3 KB a line, so about 17 MB for the 120 strip and about 48 MB for the six-frame 35 mm strip (read at level 1), counted in Task 9's peak memory; the 4,096-bin histograms are per level, not per line *(IH2-S2)*.

**1. Bare light, opaque, and the film candidate, before any base** *(R2, IH2-S1)*. A global percentile can't seed the base: a full-scale open holder covering more than 0.1 % of the level makes the 99.9th percentile bare light itself, after which nothing is ever classed open (the reviewer's 160 × 128 case, a 10-pixel open margin, film `[0.6, 0.4, 0.2]`: the holder would be taken for border and `[1, 1, 1]` stored as `Border`). So, from each edge inwards, the **edge plateaus**: runs of lines (each column over the middle half of the rows, each row over the middle half of the columns) whose per-channel median transmission and channel ratios stay within `REBATE_BAND` (0.08, in density) of each other. Of these, outermost first: a plateau **brighter than the next one inwards by at least `EDGE_STEP` (0.15) in every channel**, or clipped at the scan's full scale, is **bare light** (an open holder); one darker than the next by more than 1.7 in density (2 %) in every channel is **opaque** (an opaque holder). The first plateau inwards of those that has at least 2,000 pixels is the **film-border candidate**, and its per-channel median is the provisional base `P`. **Only then** are pixels classed: **open** (bare light: a sprocket hole, a gap in the holder) where its density from `P` is below −`EDGE_STEP` in every channel; **opaque** where its transmission is under 2 % of `P` in every channel. If no side has a film-border candidate, or the only bright plateau is clipped at full scale, there is **no credible film border**: step 2 never says `Border`.

**1b. The border** (found, never stored). Per line, the median density from `P` of the pixels that are neither open nor opaque, and the share that are. From each edge inwards: the **holder** is the run of lines that are mostly (over half) open or opaque; the **border** is the run after it whose median stays within `REBATE_BAND` of the lowest; the picture starts where the median rises above the border's by `EDGE_STEP` and stays above it for `EDGE_RUN` (8) lines. Each side on its own; a side where no border is found (the ends of an extended frame or strip, a tightly framed scan) ends at the holder or the scan's edge.

**2. The base.** With a credible film border: the median, per channel, of the border pixels found on any side that are neither open nor opaque (sprocket holes and holder left out), at least 2,000 of them: `BaseFrom::Border`. Otherwise: the roll setting's base if given (`Roll`), otherwise the 99.9th percentile of transmission per channel of the measured area below, open pixels left out (`Estimated`, with the notice of call C8). **Bare light is never stored as a measured base** *(R2)*. `DetectBase` stops here.

**3. The black and white points** (`align` only). The **measured area** is the user's trim if there is one (Auto pressed after trimming measures inside it, reviewer's C4); otherwise the level less the holder and border found on each side. Inside it, less a further 2 % margin, open and opaque pixels left out, the density per channel from a 4,096-bin histogram over 0..`DENSITY_MAX`: `shadows_c` = the 0.1st percentile, `highlights_c` = the 99.9th (call C4: a first recipe, tuned on the benchmark and checked on other scenes, Task 16); then `make_valid`. Without `align`: `Conversion::neutral(base, base_from)`.

**4. What else is set** (call C11, Ste 28 November). First Auto: exposure, contrast and the balances 0. Auto pressed again (`AutoMode::Again`): the base and the black and white points are worked out again, and exposure, contrast and the balances are kept from `current`. `DetectBase`: only the base and `base_from` change.

- [x] **Step 1: The generated negatives** (`pe-testkit`): `negative(NegSpec)`: a scene of known linear values (a grey ramp, three colour patches, noise of known spread) made into a negative with a known base and density curve per channel, 16-bit, untagged, with SilverFast's `Negative=Yes`, `Gamma=1` XMP. `NegSpec` gives the size, the base, `border: [u32; 4]` (per side, 0 for none), `holder: Holder::{None, Opaque(u32), Open(u32)}`, `sprockets: bool` (35 mm holes of bare light in the long-edge borders), `frames: u8` with `overlap: u32` (a strip of frames whose scenes add in density where they overlap, as Ste's double exposures, pictures running off both ends), and `channels: 1 | 3`.
- [x] **Step 2: Failing tests.**
  - `auto_recovers_a_known_negative`: base within 1 % (`Border`); converted, the grey ramp is neutral (the three channels within 2 % of each other at every step) and runs from black to white.
  - `auto_reads_a_strip_with_border_on_the_long_edges_only`: a three-frame 120 strip (proportions 56 × 175, overlapping frames, border on the long edges only, pictures off both ends): base within 1 % (`Border`); the black and white points within 2 % of Auto's on the same picture with the border cut away.
  - `auto_ignores_an_open_holder_and_sprocket_holes` *(R2, IH2-S1)*: the reviewer's case (160 × 128, a 10-pixel full-scale open margin, film `[0.6, 0.4, 0.2]`) and open margins of 2, 10 and 30 pixels, with neutral and coloured film, all-round and long-edge-only borders, and a 35 mm border with sprocket holes: the base within 1 % of the film's and `Border`, never `[1, 1, 1]`; an open margin with no film border: `Estimated` (or `Roll`), never `Border`.
  - `auto_keeps_an_opaque_holder_out`: an opaque holder and no border: `Estimated`; the points within 2 % of Auto's on the frame without the holder.
  - `auto_without_a_border_estimates_and_says_so`: no border, no holder: `Estimated`; with a roll base given, `Roll` and that base.
  - `auto_measures_inside_the_users_trim`: a trim set over half the picture: the points come from inside it only.
  - `auto_again_keeps_the_adjustments`: with `AutoMode::Again`, exposure, contrast and the balances are `current`'s; the base and points are worked out again.
  - `auto_on_a_flat_frame_is_valid`: a flat grey frame, pure black, pure white, a single-colour scene, a low-contrast (fog) scene, 64 × 64 and 63 × 40: a valid conversion every time, no panic, no division by zero.
  - `auto_gives_the_same_bits_twice`: twice on one thread and once on eight: identical results.
  - `auto_reads_the_level_by_its_short_side`: a 5,500 × 16,500 strip and a 5,500 × 6,800 frame are read at levels of the same short side.
  - `auto_reads_a_35mm_strip_with_sprocket_holes` *(IH2-S2)*: a generated six-frame 35 mm strip (about 29,000 × 3,000), overlapping frames, sprocket holes in both long-edge borders, pictures off both ends: base within 1 % (`Border`); its per-line statistics within the memory stated in step 0.
  - `detect_changes_only_the_base` *(IH2-S7)*; `the_median_transmission_is_the_measured_areas`.
  - `auto_without_align_keeps_the_film_colour`: `align: false` gives `neutral(base, base_from)`, whatever the scene.
  - `auto_is_quick`: under 300 ms in release on the Mac for a 120 frame at the design's size (about 5,500 × 6,800) for a three-frame 120 strip (about 5,500 × 16,500) and for the six-frame 35 mm strip (about 29,000 × 3,000): `#[ignore = "timing: run by hand in release"]` *(C8)*; Task 9 measures both machines.
  - `samples.rs` (when `samples/` is there): on `64_Bit_HDRi_RAW.tif`, Auto gives a valid result; its base source and measured area are written out for Billy to look at (no expected value: the sample's border is thin and uneven).
- [x] **Step 3:** FAIL. **Step 4:** Implement. **Step 5:** PASS; gates. Commit: `feat(engine): Auto: the film base and the black and white points`. **Step 6:** One Opus check; fixes; push.

---

### Task 8: Opening a raw negative

**Files:** `crates/pe-app/src/{worker.rs,session.rs,photo_state.rs,notices.rs}`, `crates/pe-engine/src/history.rs` *(IH2-N6)*, `crates/pe-app/src/app/top_bar.rs`, `crates/pe-app/src/export/folder_memory.rs`, `crates/pe-engine/src/input_profile.rs`, `crates/pe-engine/tests/samples.rs`, `crates/pe-app/tests/opening_raw.rs` (new).

- **When Auto runs:** whenever the **current version** of an open raw negative has `conversion: None`, no Auto is pending for it, and the photo is **not frozen** (a frozen photo is never asked, so nothing is re-asked frame after frame, *IH2-N10*). That is: a first open (no edits file); the first showing since this stage of each version of an edits file saved before it (Review Focus 1; each version on its own, when it is first shown); after *Discard* or *Start again* back to a document with none; and after the scan type is changed to raw negative (below). Once a version has a conversion, it never runs by itself again (Global Constraints).
- **What is asked** *(B2, A9, S3-P4)*: `Job::Auto { photo, opening, version, doc: Arc<EditDoc>, request: u64, mode: AutoMode, roll_base, align }` on the worker, as `Job::Sample` and `Job::Histogram` carry `opening` and the document (`worker.rs:179-200, 1081-1095`). `PhotoState::revision` is not used: it rises on things that are not edits (`photo_state.rs:719-830`) and restarts on every opening. `align` is `!doc.film.colour_intended()`; `request` counts up per photo.
- **While Auto works, edits wait** *(B3, S3-P4; call C10, Ste 28 November)*. The photo is in a short **starting** state: "Working out the conversion…" shows over the grey of the empty viewer (call C9); every edit is refused, changing nothing (panels, eyedroppers, the trim tool, presets, Copy from previous, shortcuts, Undo and Redo); switching photo or version, closing and quitting still work. Auto takes well under a second on a frame (Task 7), so this is a brief pause, and no answer can ever land on top of a choice made after asking.
- **Who owns the wait** *(R3)*. The starting state is owned by `(photo, opening, version, request)`, and only that owner's answer, or that owner being cancelled, ends it. Every answer is checked **before** it is treated as success or failure: if its `opening`, `version`, document (`Arc::ptr_eq`) and `request` don't all match the current owner, or the photo is frozen, it is **ignored and changes nothing**, not even the current wait. Switching away cancels the old owner's state (its job is dropped where the worker can); switching back starts a new owner with a new request. So request A's late answer, or late error, can never end request B's wait or unlock B's edits.
- **The answer**, when it matches, is applied by `PhotoState::start_with_auto(conversion)`: through `make_valid`; by `History::replace_start` (new, in `pe-engine/src/history.rs`: replaces the base of a history that has only its starting step) or, after a scan-type change, by `History::replace_newest` (below); one of the two always holds, because edits wait; `fresh` keeps the document without a conversion, so *Start again* works Auto out again; `revision` rises, so **the result is saved** by the next save (Ste, call C17): opening a raw negative writes its edits file, hidden as every edits file is. On a photo that can't be saved (read-only, or unconfirmed: `may_persist()` false, `photo_state.rs:533`) Auto is applied for viewing and not saved, so it is worked out again on the next open; the read-only notice already says changes aren't kept.
- **Auto pressed again and Detect** *(IH2-S7)*: the same job with `AutoMode::Again` or `DetectBase`, the same owner rule and the same wait for edits; the picture stays as it is with "Working out…" in the panel; the answer is an ordinary undo step ("auto conversion", "detect base") by `commit`, never `replace_start`. A failure changes nothing and says so in the top bar.
- **When Auto fails** (`auto_conversion` returns `Err`, for the current owner): the starting state ends; the photo gets `Conversion::default()` with `BaseFrom::Default` as its starting point (saved, so it is not asked again on every open), and a badge: "Auto couldn't measure this scan: set the film base with the eyedropper in Negative Conversion".
- **Special film** (call C6, Ste 28 November): souped, redscaled or cross-processed: `align` is false, so Auto finds the base only. The starting conversion is **the roll setting** if Ste set one for this folder and it fits (the same film kind, ticks and channel count), whole, base included (`BaseFrom::Roll`); otherwise `neutral(Auto's base)`. The roll setting is never "whichever frame was edited last". Ticking one of the three on a photo that already has a conversion changes nothing in it (reviewer's C6): the tick only governs what happens when there is none.
- **The roll setting** (Ste, 28 November, calls C6 and C8; *B8, C2*): `FolderMemory` gains `roll: Option<RollSetting { conversion: Conversion, film: FilmKind, ticks: (bool, bool, bool), channels: u8 }>`. It is written **only** by the panel's *Use for this roll* command (Task 10), once per command, on the worker, never during a drag. It is read through `Conversion::validate` and the channel count checked: anything invalid is ignored as if absent (`load_folder_memory` reads it unchecked today, `folder_memory.rs:42-52`). Its base is Auto's `roll_base` for a scan of the same film and channels.
- **Notices** *(B11; Ste, call C8)*: `Notice::RawNegativeNotConverted` goes. New, as session-owned badges built as `String`: *base estimated* ("No film border could be confirmed: the film base was estimated. [Reworded in Task 10, decision 218: the old words, "No film border found", were false for an inferred border.] For the best colour, pick it with the film-base eyedropper in Negative Conversion, or use the roll's setting"), shown while the current conversion's `base_from` is `Estimated`, so it survives a reopen and goes when the base is set another way; *Auto failed* (above); and Task 3's colour-kept badge.
- **Changing the scan type** *(B13, IH2-S6)*. To raw negative: one undo step "film setup", tagged as a scan-type change to raw negative; the scan is rebuilt with the identity linearizer (a rebuild, as a profile change is today); if the version has no conversion, Auto runs (starting state). Its answer, when the newest step is that tagged change, is put into that step by `History::replace_newest` (new: replaces the newest step's document, keeping its name and place), so one Undo returns to the scan as it was. This holds however often Auto is asked again for it (a dropped answer, a switch away and back), because edits wait and nothing can come after the tagged step meanwhile. From raw negative **or raw positive** to a developed scan: the trim is cleared in the same step (developed scans have none, call C5, *IH2-N9*); the conversion stays in the document, unused, so changing back restores it. From raw negative to raw positive: the trim stays.
- **The start-up path** (stage 2 open item): a scan named on the command line is made absolute (`std::path::absolute`) before anything uses it, so the strip lists its folder however it was named.
- **Thumbnails** (call C14): a raw negative's thumbnail in the strip shows the negative, marked "not yet converted", until it has a saved conversion; then its stored preview (converted) as for any edited scan. A failed or dropped Auto is not mistaken for a conversion.

- [x] **Step 1: Failing tests** (`opening_raw.rs`, on the test `World` of `persistence.rs`, with Task 7's generated negatives, at least 128 px each way):
  - `a_raw_negative_opens_converted`: no edits file: after the worker answers, the document has a conversion and **no trim**; `can_undo()` is false; an edits file is written, hidden, holding the conversion.
  - `a_read_only_raw_negative_is_converted_but_not_saved` *(C7)*.
  - `a_raw_negative_with_no_conversion_set_gets_auto_once`: from `format3_stage2.pedit`: Auto runs; its tone (the curve) is kept (Ste, call C16); reopened, Auto does not run again.
  - `each_version_gets_auto_when_first_shown`: the fixture's second version gets Auto when switched to, and not again after.
  - `auto_runs_once_only`: reopen, switch away and back, a new version (a copy), Undo at the start: no second Auto.
  - `edits_wait_while_auto_works`: with the answer held: a panel edit, an eyedropper, a preset, Copy from previous, a shortcut, Undo: each changes nothing; switching photo and closing work.
  - `a_late_auto_after_switching_away_and_back_is_dropped` *(R3)*: request A held; switch away and back; request B held. Release A: B is still pending and edits still wait. Release B: exactly one starting conversion, B's. The same with A answering `Err`, and with A released after B.
  - `auto_failing_ends_the_wait`: an `Err`: the starting state ends, `Conversion::default()`, the badge; reopened, no Auto.
  - `discard_and_start_again_work_auto_out_again`: before the first save, *Discard*, and separately *Start again*: Auto runs again; each ends converted with `can_undo()` false.
  - `special_film_never_auto_converts_on_open`: souped, redscaled, cross-processed, each from the user's tick on a raw negative opened afterwards and from the folder's memory: `align` is false every time; with a fitting roll setting, that conversion; with one for another film or channel count, `neutral(base)`. (Presets and Copy carry no film ticks, so they cannot set these, *B12*.)
  - `ticking_souped_later_keeps_the_conversion`.
  - `the_roll_setting_is_checked_when_read`: a roll setting with base 0 or `1e39`: ignored.
  - `a_drag_writes_no_roll_setting`: 100 conversion drag steps write nothing to the folder memory *(B8)*.
  - `the_base_estimated_notice_survives_a_reopen_and_goes`.
  - `changing_the_scan_type` *(B13, IH2-S6, IH2-N9)*: developed → raw negative: Auto runs, one Undo returns to the developed scan, also when the first answer was dropped (a switch away and back) and Auto asked again; raw negative → developed and raw positive → developed: the trim is cleared, the conversion unused; raw negative → raw positive: the trim kept.
  - `auto_again_and_detect_are_undo_steps`: each waits like Auto, then is one undo step; a stale answer is ignored.
  - `a_frozen_photo_is_never_asked_for_auto` *(IH2-N10)*.
  - `a_relative_start_path_still_lists_the_folder`.
  - `samples.rs`: `64_Bit_HDRi_RAW.tif`'s notice is no longer `RawNegativeNotConverted`.
- [x] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates; golden and samples. Commit: `feat(app): Auto when a raw negative opens; the roll setting for special film`. **Step 5:** One Opus check; fixes; push.

---

### Task 9: Conversion redraw on the real drag path (before any panel)

**Files:** `crates/pe-app/examples/redraw_bench.rs`, `crates/pe-app/src/debug.rs`, the results file.

- [x] **Step 1:** `redraw_bench` gains `--raw <scan>` and conversion drags (exposure −3 → 3 over 100 steps; contrast; one channel's black point), and an open-to-sharp run for a raw negative (`--open-raw`) that **opens through a `Session`**, so Auto is asked in the session's own order, not by the bench driving the `Worker` directly (`redraw_bench.rs:160-176`) *(B9)*. The open-to-sharp time runs from the open to the first sharp frame drawn **with the conversion set** (the reduced level, Auto, the plan and the sharp tiles included); `--debug`'s `SharpTimer` (`debug.rs:67-79`) counts only such frames, so "Working out…" or a negative never stops it. `--debug`'s readout counts conversion drags like tone drags. `--split` runs the conversion drag with the split view open *(B5)*.
- [x] **Step 2:** Mac: the raw sample, a generated 120 frame (about 5,500 × 6,800), a generated three-frame 120 strip (about 5,500 × 16,500) and a generated six-frame 35 mm strip with sprocket holes (about 29,000 × 3,000, *IH2-S2*), all as 64 Bit HDRi RAW: edits drawn a second during each drag, with and without tone set, and with the split view; the plan's build time per step; open to first sharp converted view; **peak memory**. Record in `2026-11-28-stage-3-results.md` (new; and PLAIN).
- [x] **Step 3:** If a drag is under target (30 on the Mac), look at where the time goes before changing anything (with tone set, a conversion drag re-runs the whole tone stage, and Task 1's cache can't help it, so 30 with tone set may not be met: the number is reported, *A18*). Plans are reused for an unchanged conversion (Task 5). Any change keeps every output identical (hash of every tile).
- [x] **Step 4: PC step** (handover): the gates, golden, samples, and the same bench on the laptop, including the plan's build time *(reviewer)*: target 15; open to sharp under 6 s with a 120 HDRi RAW frame (Ste's if supplied by then, else the generated one); both strips' open time, drag rate and peak memory (under 2.5 GB) recorded.
- [x] **Step 5: The milestone check** (above), with Ste, on both machines. **Done 30 November: all four pass on the Mac and on the laptop** (results file, "Task 9: milestone check"). Next: the independent engine milestone review.

---

### Task 10: The Negative Conversion panel

**Carried in from the engine milestone review (30 November, 9/10; decisions 215 to 217), as acceptance tests of this task's controls:** **S3-ENG-1:** `Session::auto_housekeeping` gives every Auto job `align: !colour_intended()`; pressing **Auto** (`AutoMode::Again`) on Souped, Redscale or Cross-processed film must align (opening still skips it; `DetectBase` stays base-only; one undo step; exposure, contrast, balances and on/off kept). Session tests for each flag and the three together, and Undo restores. **S3-ENG-2:** a reused roll base keeps its source: carry `BaseFrom` (`Estimated`) with the roll's base, not just the three numbers, in both the no-border fallback and the whole-conversion special-film path; the badge shows ("roll setting, estimated base" or the two facts apart) and survives save and reopen; tests for the estimated fallback, the estimated special-film roll, a measured control and save/reopen, **checking the badge as well as the base**. Both before *Use for this roll* (Task 13) is routine. **S3-ENG-M1:** decide how an inferred base (side agreement only, decision 209) is shown and saved before *Use for this roll* is finished; the simplest is to reuse `Estimated`; any richer form follows the saved-format rules; keep the bare-light case (0.99 on base [0.6, 0.4, 0.2]) in the tests, with its expected confidence. **Decision 201 notice (reviewer Q6):** a separate linearity-notice predicate, not a change to `has_raw_negative_markers`: a recognised linear SilverFast RAW (`Gamma=1` with the HDR/raw evidence) gets no non-linear-data warning even when `Negative=No`; "not recognised as linear RAW" and "not marked negative" read differently.

**Files:** `crates/pe-app/src/panels/conversion.rs` (new), `crates/pe-app/src/panels/film_setup.rs` (profile picker hidden for raw negatives, *A4, C12*), `crates/pe-app/src/app.rs` (panel order; `show_panel`'s offered check, *B15*), `crates/pe-app/src/app/` (window tests), `crates/pe-app/src/app/curve_keys.rs` (`Window` with a raw-negative scan of at least 128 × 128, *B12*).

- **Where:** after Film Setup, before Colour Balance (design 11.1), for **every** raw negative, colour or grey, and nothing else *(B15)*. Open to start with on a raw negative.
- **What it holds,** top to bottom: the film base swatch with its eyedropper (Task 11), where it came from ("from the border", "the roll's", "estimated", "picked", "from a preset"), and *Detect* (the base from the border again, **the base only**: `AutoMode::DetectBase`, with Auto's owner and edits-wait rules, one undo step "detect base", *B14, IH2-S7*); **Auto** (Auto again: one undo step "auto conversion"; keeps exposure, contrast and the balances, Ste's call C11; for special film it aligns: Auto pressed is the user's choice, design 7); *Exposure* (−3.0 … +3.0 stops, step 0.05); *Contrast* (−100 … 100, step 1); *Shadows* and *Highlights* rows of Red / Green / Blue balance sliders (−100 … 100, colour only); the *Black* and *White* eyedroppers (Task 11); *Trim…* (Task 12); *Use for this roll* (stores this conversion as the folder's roll setting, Task 8; one file write; says so in the top bar). Every number can be typed. The shared panel frame (`tool_panel.rs`): fold, on/off, Reset.
- **Off** shows the raw negative with the tone tools still applied, and exports that way (call C11). **Reset** gives `neutral(base, base_from)`: the base and the trim stay (call C11).
- Temperature and tint are the Colour Balance panel's, right after (call C1); there is no second pair here.
- **Drags** are one undo step, through stage 2's drag tokens. Typing a number is one step.
- **The histogram:** Task 5 added `conversion` and the trim to `same_levels_input` and `same_curves_input`.

- [x] **Step 1: Failing tests** (window tests on `curve_keys::Window` with a 160 × 128 raw negative, as stage 2's panels):
  - `the_panel_is_there_for_raw_negatives_only`, including a grey raw negative; `it_comes_after_film_setup`; `cmd_shift_n_on_a_positive_does_nothing` (with Task 14).
  - `a_conversion_drag_is_one_undo_step`; `typing_a_number_is_one_step`.
  - `off_shows_the_negative_and_on_brings_it_back`; `reset_keeps_the_base_and_trim`.
  - `auto_again_is_one_undo_step_and_keeps_the_adjustments`; `detect_changes_only_the_base`.
  - `use_for_this_roll_writes_the_roll_setting_once`.
  - `a_conversion_change_makes_the_graphs_stale` and `a_trim_change_makes_the_graphs_stale` *(B16)*: `shown_levels_histogram()` and `shown_curves_histogram()` stop being current (`session.rs:495-527`), then become current again with new counts.
  - `balance_rows_are_hidden_for_a_grey_scan`; `the_profile_picker_is_hidden_for_raw_negatives`.
- [x] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): the Negative Conversion panel`. **Step 5:** One Opus check; fixes; push. **Step 6:** Ste's Mac hand check (Billy writes the steps, on copies, *C13*); PC step.

---

### Task 11: The conversion eyedroppers

**Engine milestone review (30 November):** scanner samples must use `sample_both` (the mean of the scanner samples is not the mean of the converted working pixels). Where only one edge is available (the thin-border case: Auto rejects a lone band with no other evidence), the base pick here is the fallback, not a lower width limit (decision 217).

**Files:** `crates/pe-app/src/tools.rs`, `crates/pe-app/src/worker.rs` (`Job::Sample` answers with the scanner mean and its `ConversionTrace`, or the working mean and its `ToneTrace`), `crates/pe-app/src/view/viewer.rs` and `crates/pe-app/src/view/whole_scan.rs` (new: the kept whole-scan view, built here and reused by Task 12's trim tool, *IH2-S3*), `crates/pe-engine/src/render.rs` (`sample`), `crates/pe-app/tests/image_tools.rs`.

**The types** *(B17)*: `SamplePurpose::Conversion(ConversionDropper)` with `ConversionDropper::{Base, Black, White}`, beside stage 2's `SamplePurpose::Eyedropper(ToolKind, Eyedropper)`; `handle_sample`'s `usable` check reads the `ConversionTrace` for these and the `ToneTrace` for stage 2's (`tools.rs:233-241`). All three are off while Auto is working (Task 8).

Three, in the panel (call C7):
- **Film base** *(B1, S3-P6)*. While it is armed, the viewer shows the **whole scan**, untrimmed, by the **kept whole-scan view** this task builds (`WholeScanView`: a copy of the document with `trim: None`, built once when the view starts and kept, rebuilt only when the document changes under it, so pacing sees one document and the view goes sharp and stays still; Task 12 reuses it, *IH2-S3*), with the trim drawn as a dimmed outline; the saved trim never changes. A click is placed in level 0 source coordinates (unturned), anywhere in the scan, so the border can be picked even when the trim has cut it away, at every turn. Esc, another tool, a switch or the click's completion puts the trimmed view back. The base becomes the square's **mean scanner values** (Task 5's scanner product, averaged in linear light over the 5 × 5 square), `base_from: Picked`. Refused, changing nothing, when the sample is darker than the measured area's own 50th percentile of transmission in any channel (it is not film border; the message says so). That percentile is `AutoResult::median_transmission` (Task 7, *IH2-S7, B14*): the worker keeps it from this opening's last Auto; if no Auto has run in this opening (the photo already had a conversion), the worker works it out once, by Auto's own measurement without applying anything, when the eyedropper is first armed, and the click waits for it. Never on the UI thread. A scan with no border can't be helped by clicking: the badge offers the roll setting instead (call C8).
- **Black** *(S3-P2)*: click what should be black. Each channel's black point is set so that the sample's `t` is 0 (its density becomes `lo` in each channel), the balance unchanged, the white points kept. It sets the **pre-contrast, pre-exposure** end: with contrast and exposure at 0 the sample comes out 0; with them set, where `t = 0` lands after them.
- **White:** the same for `t = 1`. With exposure +1 the sample comes out at 2 and with exposure −3 at 1/8 (`2^exposure`), as the formula says; the panel's tooltip says "sets the white point, before exposure".
- **Ends that can't be set** *(S3-P2, IH2-N3)*: if the new point would have to be moved by `make_valid` to be valid (a black point at or past the white less `MIN_SPAN`; a white point at or below the black plus `MIN_SPAN`; a black point below density 0 once its balance is taken off, as for a sample brighter than the base), the eyedropper is **refused, changing nothing**, and the top bar says why ("That point isn't darker than the white point: set the white point first", "That point isn't lighter than the black point: set the black point first", "That point is clearer than the film base: pick the base again"). A white point past `reachable_density` can't arise from a sample (its density is at most that by construction), so it needs no message. An accepted point is saved and reopened unchanged (the read grid rounds, never moves, a valid value: Task 2).
Grey is left to Levels' grey eyedropper and Colour Balance (call C7).

The trace is in f64 through the reference (Task 4), so an averaged sample between steps is exact. Samples carry the tool use and a sequence number (stage 2's rules): a sample after Esc, another tool, a switch or a version change makes no edit; an ordinary click whose sample comes after the release still completes once (S2-M3-R1).

- [x] **Step 1: Failing tests.**
  - `conversion_eyedroppers_at_the_extremes_stay_valid`: a black pixel, a pixel brighter than the base, a pixel equal to the base, the holder's opaque edge, a patch half dark and half light, a grey scan: a valid conversion or a refusal, every time.
  - `the_black_eyedropper_makes_the_sample_black`, `the_white_eyedropper_makes_the_sample_white`: through `trace_scanner`, each channel's `t` within 1e-5 of 0 or 1 (the f32 storage of densities up to 4 gives about 2.4e-7 / span, 4.8e-6 at `MIN_SPAN`, *IH2-N2*), at spans of `MIN_SPAN`, 0.5 and 2.0; with exposure and contrast 0, the output within 1e-5 of 0 or 1; the white sample's output within 1e-5 of `2^exposure` at exposure −3 and +3 *(IH2-S11)*.
  - `an_end_that_cant_be_set_is_refused` *(IH2-N3)*: a black point not darker than the white less `MIN_SPAN`; a white point not lighter than the black plus `MIN_SPAN`; a black sample clearer than the base: no change, the message, each.
  - `an_eyedropper_point_survives_save_and_reopen`.
  - `the_base_eyedropper_reaches_the_border_outside_the_trim`: a trim that cuts the border away, at every turn: a click on the border is accepted and the base is the border's; the trim is unchanged.
  - `the_base_eyedropper_refuses_the_picture`; `a_base_sample_after_a_switch_makes_no_edit`; `a_base_eyedropper_click_completes_after_release`; `the_eyedroppers_are_off_while_auto_works`.
- [x] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): film base, black and white eyedroppers`. **Step 5:** One Opus check; fixes; push.

---

### Task 12: The trim on the image (by hand)

**Files:** `crates/pe-app/src/trim_tool.rs` (new), `crates/pe-app/src/view/viewer.rs` (the overlay; the whole-scan view is Task 11's `WholeScanView`, reused, *IH2-S3*), `crates/pe-app/src/tools.rs`, `crates/pe-app/src/session.rs` (`end_tool_uses`), `crates/pe-app/src/shortcuts.rs`, `crates/pe-app/src/before_after.rs`.

The trim is **set by hand only** (Ste, 28 November). There is no *Detect* for the trim.

- *Trim…* (in the panel; for raw positives, in Film Setup) starts the tool: the viewer shows the **whole** scan, the parts outside the trim dimmed, the trim's edges and corners as handles. With no trim yet, the handles start at the scan's edges.
- **The whole-scan view** *(B6)*: Task 11's `WholeScanView`: a copy of the document with `trim: None`, **built once when the tool starts and kept** (as `BeforeCache` keeps the before document), so pacing (`pacing.rs:506, 542`, which compares documents by `Arc::ptr_eq`) sees one document, and the view goes sharp and stays still. It is rebuilt only when the document changes under it. Entering and leaving the tool changes the layout (`viewer.rs:450-457`), so the view is fitted again on entering and leaving; the zoom within the tool is kept while it is in use. Accepted: the user's zoom before the tool isn't restored.
- Dragging an edge or a corner moves it (whole level 0 pixels, at least 64 each way, inside the scan). *No trim* takes it off. The tool is not offered on a scan with a side under 64 (`Trim::make_valid` gives `None`, *B12, C9*).
- **Enter** or *Done* commits the trim: one undo step "trim". Enter does nothing while a text field has focus. **Esc** leaves the trim as it was.
- **What ends the tool** (as Esc): everything that ends image tools today, `end_tool_uses` (`session.rs:1110-1124`): Undo, Redo, adding, deleting or switching a version, Resolve, Discard, Reload, a photo switch and closing; and another tool, or closing the panel. An Undo while trimming therefore never commits a held trim.
- **Split view and `\`** *(B6)*: the split view closes while trimming, and holding `\` does nothing, so before and after are never drawn under different layouts.
- **Panning** *(B6)*: Space-drag and middle-drag pan as they do now (`viewer.rs:505-520`) and take precedence over the handles; a plain drag on a handle moves it.
- Turned photos: the handles work in what is seen; the trim is stored unturned.
- Arrow keys while the tool is in use do not step the strip (stage 2, B3).

- [x] **Step 1: Failing tests** (on `Window` with a 160 × 128 raw negative, *B12*). `the_whole_scan_shows_while_trimming`; `the_whole_scan_view_goes_sharp_and_stays`; `enter_commits_one_step`; `enter_in_a_text_field_does_not_commit`; `esc_changes_nothing`; `undo_while_trimming_ends_the_tool_without_committing`; `a_switch_while_trimming_changes_nothing`; `split_view_closes_while_trimming`; `space_drag_pans_over_a_handle`; `handles_work_on_a_turned_photo`; `the_trim_stays_inside_the_scan_and_at_least_64`; `no_trim_tool_on_a_scan_under_64`; `arrows_while_trimming_do_not_change_photo`.
- [x] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): the trim on the image`. **Step 5:** One Opus check; fixes; push; Ste's hand check (on copies).

---

### Task 13: Film stocks, the film base, and Copy from previous

**Files:** `crates/pe-app/src/settings_presets.rs`, `crates/pe-app/src/session/presets.rs`, `crates/pe-app/src/session.rs` (the "edited" mark), `crates/pe-app/src/photo_state.rs`, `crates/pe-app/src/panels/settings_menu.rs`, `crates/pe-app/tests/settings.rs`, `crates/pe-app/tests/data/preset_format1_stage2.json` (new, written by the stage 2 code).

**Two groups, not one** (Ste, 28 November, call C13):
- `Group::Conversion` ("Negative conversion"): a **film stock**, a general starting point: the black and white points, the balances, exposure and contrast. **No base, no trim.** This is the design's "film stock" (design 7, call 7): no film-stock list ships with the app.
- `Group::FilmBase` ("Film base"): **a roll's measurement**: the base and where it came from. Applying it sets the base with `base_from: Preset`, except that a base saved while `Estimated` stays `Estimated` (the notice stays: a copy doesn't make an estimate measured).
- Both are offered only on raw negatives, and applied only to a photo with the same channel count (a colour base on a grey negative, or the reverse, is skipped, and the top bar says so) *(B7)*. `Group::offered` and `apply` take the scan type and channel count (`settings_presets.rs:77, 268`). The trim is never in a preset.
- `GroupValues::check` runs the conversion's checks on the group's fields (`settings_presets.rs:252`), so a bad value makes the preset unusable *(B7)*.
- Applying a preset no longer touches the roll setting; only *Use for this roll* does (Task 8, Ste's call C6).

**Formats** *(C3, B7; Ste, call C18)*: the reader accepts formats 1 and 2 (`settings_presets.rs:415` refuses anything but the current one today, which would make every saved preset unusable); format 1 reads as format 2 with neither new group. A preset is **written as format 1 unless it holds a conversion or film-base group**, so tone-only presets saved by this build still load on the stage 2 build on the PC. A format 2 preset is refused by the stage 2 build as too new, and a tone-only preset written by this build (format 1) loads there unchanged (both seen, not assumed, *C-M2, IH2-N11*: a worktree check at `71d216e`, recorded in the handover).

**Copy from previous photo** *(B4)*: `PreviousPhoto` (`session/presets.rs:21-48`) gains the conversion, the scan type and the channel count, and is no longer `None` just because the tone is identity. A photo counts as edited (`take_tone_edited`, `photo_state.rs:682, 690`; `session.rs:1827-1831`) after any edit by the user, the conversion's included; Auto's starting point doesn't count. Copy includes the whole conversion (base and `base_from` as they were; never the trim) when both photos are raw negatives with the same channel count (design 5.4: "the one-conversion-per-roll case"); otherwise tone only, as now.

- [x] **Step 1: Failing tests.**
  - `a_format_1_preset_still_loads` (the fixture written by the stage 2 code).
  - `a_tone_only_preset_is_written_as_format_1`; `a_preset_with_a_conversion_group_is_format_2`.
  - `a_film_stock_preset_has_no_base_or_trim`; `a_film_base_preset_keeps_the_base_and_its_source`; `an_estimated_base_stays_estimated_through_a_preset`.
  - `the_conversion_groups_are_offered_only_on_raw_negatives`; `a_colour_base_is_not_applied_to_a_grey_negative`.
  - `copy_from_previous_carries_the_conversion`: after only conversion edits on the previous photo; not the trim; not between a raw negative and a positive.
  - `auto_alone_does_not_make_a_photo_previous`.
  - `applying_a_preset_leaves_the_roll_setting_alone`.
  - `bad_preset_files_are_refused` extended: a conversion group with `1e39`, base 0, black above white (and `NaN` through the check directly, *C-M1*).
- [x] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): film-stock and film-base presets; Copy from previous carries the conversion`. **Step 5:** One Opus check; fixes; push.

---

### Task 14: Before and after, shortcuts, the top bar

**Engine milestone review (30 November):** the before document must keep the conversion (reviewer's note for this task).

**Files:** `crates/pe-app/src/before_after.rs`, `crates/pe-app/src/shortcuts.rs`, `crates/pe-app/src/app.rs`, `crates/pe-app/src/app/top_bar.rs`, `crates/pe-app/src/app/top_bar_layout.rs`.

- **Before** (stage 2's call C1, held `\` and the split view) keeps the conversion and the trim: Before is every tone tool off, as now. The conversion's own off switch shows the negative (call C12).
- **The before document follows the conversion** *(B5)*: `before_doc` lists every field (`before_after.rs:47-56`), and `BeforeCache::get` keeps the before document while film, profile and geometry are unchanged (`before_after.rs:80-87`); `conversion` joins that comparison, so a conversion change redraws the before side. **During a conversion drag the before side holds still** (its document is rebuilt once the drag ends, as `pacing.rs:203-206` expects "the same before document through a whole drag"), so the before stream never competes with the edited side on every step. Task 9's `--split` run measures it.
- **Shortcuts** (design 11.3; the full table is the stage plan's): none of Photoshop's apply to a negative conversion. New: `Cmd/Ctrl+Shift+N` opens and scrolls to Negative Conversion (the fold-on-second-press rule of decision 163), offered on any raw negative, grey ones included (`show_panel`'s `offered` check, `app.rs:555-559`, allows only Levels and Curves on grey scans today), and doing nothing on anything else *(B15)*. No clash: there is no Cmd+N, and `matches_logically` needs the Shift. The trim tool has no key until stage 7's crop (`C`).
- **Top bar:** the new badges (base estimated, Auto failed, colour kept, roll setting stored) fit the one-row bar (decision 161); `top_bar_layout` tests extended with each, and with a profile notice and the colour-kept badge at once.

- [x] **Step 1: Failing tests.** `before_keeps_the_conversion`; `before_follows_a_conversion_change`; `before_holds_still_during_a_conversion_drag`; `cmd_shift_n_opens_negative_conversion`, on a colour and a grey raw negative; `cmd_shift_n_on_a_positive_does_nothing`; `the_new_badges_fit_one_row`. **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): before/after, shortcut and badges for the conversion`.

---

### Task 15: Black-and-white raw negatives

**Files:** `crates/pe-engine/tests/convert.rs`, `crates/pe-engine/tests/samples.rs`, `crates/pe-app/tests/opening_raw.rs`.

The maths, cache, develop, Auto and panel already work on one channel (Tasks 4 to 13 test the grey case alongside). This task checks it end to end and with Ste's scan.

- [x] **Step 1: Failing tests.** `a_bw_raw_negative_is_one_channel_everywhere` (a generated grey negative: one channel in the cache, the conversion, the tone stage until toning, the export written grey when chosen, the preview); `a_bw_raw_negative_toned_becomes_rgb` (stage 2's rule A2).
- [x] **Step 2:** FAIL or PASS (record which; anything failing is fixed).
- [x] **Step 3: The sample rows** *(C10)*. `samples.rs`'s `expected()` has catch-all rows (`("35mm-bw", _)`, `("120-bw", _)`: grey, 8-bit, developed; `("souped-colour", _)`: RGB, 8-bit, developed; `samples.rs:121-131`). Each new RAW scan gets a **named row ahead of the catch-alls** (16-bit, `RawNegative`, its badge), so the existing scans' rows and `every_sample_opens_and_is_left_untouched` keep passing.
- [ ] **Step 4: Waits for Ste's B&W 16-bit HDR RAW:** `samples/120-bw` or `35mm-bw`, with its named row; the sample check classifies it, opens it converted, exports it; Ste looks at it on both machines.

---

### Task 16: The benchmark

**Engine milestone review (30 November, S3-ENG-M2):** the generated "64 Bit HDRi RAW" files (`make_raw`, `negative::Header`) have no infrared page; they are RGB only. Keep their results, **labelled as RGB-only**. Before stage acceptance, give the performance fixture a realistic full-size 16-bit infrared page the loader recognises (assert `scan.ir` exists with matching dimensions), then repeat cold open and peak memory for the frame and both strips (the 120 strip omits about 181.5 MB, the 35 mm strip about 174 MB). Do not estimate the missing peak and call it measured.

**Files:** `spikes/silverfast-benchmark/` (new; not a workspace member, as `spikes/photoshop-curves`).

**Waits for Ste's pair:** one frame scanned as an 8-bit SilverFast positive and as a 64 Bit HDRi RAW (design 7). **Asked for early**, so the pair is looked at before the curve's constants and Auto's percentiles are settled (reviewer). Also asked for: a 120 RAW **three-frame strip** (Ste, 28 November; the speed and memory checks), and two or three other frames of different kinds of scene (a sunset or coloured light, a low-contrast scene, a double exposure), so the constants aren't tuned to one frame alone.

- [x] **Step 1 (done 2 December; built and used on the grey frame, both colour frames and the ten new Kodak pairs):** The spike: `compare <silverfast.tif> <export.tif> <out dir>`: lines the two up (the SilverFast positive is cropped and may be a different size: best match of scale and offset on a reduced copy, **reported with the crop and alignment found**), then, colour-managed (both through Little CMS to Lab, D50), for the overlap: mean and 95th-percentile colour difference (CIE ΔE 2000), the mean per channel, and a picture of where they differ. Kept so the numbers can be repeated.
- [x] **Step 2 (done 2 December on both machines for the grey and colour pairs, identical numbers; recorded in the results file. Deviation, 8 December, for the reviewer to confirm: the tool exports Auto as sRGB and compares in Lab with a D65 white, both pictures read as sRGB, not 16-bit Adobe RGB with D50 as written above. Judged to matter little for brightness; it could change the colour gap a little. The Mac has not run the ten new pairs):** On both machines: Auto alone, export as 16-bit TIFF in Adobe RGB, compare. Record in the results file.
- [ ] **Step 2b: Fit view against full size** *(S3-P3, IH2-S10)*. The screen at fit, the stored preview and the histogram convert a reduced level; the export converts level 0 and then shrinks. On the benchmark frame and the other scenes: the colour difference (ΔE 2000, mean and 95th percentile) between the fit-level conversion and the level-0 conversion shrunk to the same size, recorded. A large difference on textured scenes is put to Ste with pictures before the constants settle.
- [ ] **Step 3:** **Ste's judgement**, side by side, both machines: "visibly close from Auto alone". Then Ste adjusts by hand (the panel, then stage 2's tools) until it matches or beats SilverFast in his eye. If Auto alone is not close, the calls behind it (C3: `RANGE`, `HEADROOM`, the pivot; C4: the percentiles) are tuned on this frame with Ste watching, each change recorded with the numbers before and after, and **checked on the other frames** so no frame gets worse in Ste's eye. Constants settle before the merge; recipe 1 is what they are then (Task 4).
- [ ] **Step 4:** The cross-processed scan (when supplied): no alignment on open (the tick), the conversion keeps its colour; Ste looks. A souped RAW (if supplied): the same. A double exposure: Auto's colour is sensible across the overlap, and nothing is trimmed.

---

### Task 17: Checks and stage acceptance

**Engine milestone review (30 November):** speed results print the refresh rate, visible tile count, drawn level and coarser fraction, and **both** rates (activity window and five-second). The Mac tone-heavy 28.6 to 29.0 is accepted as an explicit Stage 3 exception (decision 215); the target stays 30. The laptop's rates are not compared with the Mac's without noting its coarser level. S3-ENG-M2 fixtures (Task 16) are measured here.

- [ ] **Step 1:** Mac: the four gates; `cargo test --release -p pe-engine --test golden --test samples` with samples. The five existing golden files unchanged (`git diff --exit-code`); Task 5's stage 2 hashes unchanged; two new golden files, `conversion_colour.tif` and `conversion_bw.tif` (a generated negative at least 160 × 128, with a set conversion, a hand trim on every side and a little tone), added to `GOLDEN_FILES` *(C-M3)* and written once with `PE_REGEN_GOLDEN`, within `golden.rs`'s ±2/65535 on both machines. Record in the results file.
- [x] **Step 2 (done 2 December, PC step 44, both files match, largest difference 0):** PC: the same, the two new golden files within the same tolerance of the Mac's.
- [x] **Step 3 (done 2 December: PC steps 42, 43; in-app `--debug` figures taken on the Mac, the laptop's by the headless benches; all inside target; see the results file):** Speed on the laptop, with `--debug` (the in-app figures, *B9*), every number against its target: open a 120 HDRi RAW frame to its first sharp converted view (< 6 s); a conversion slider drag at fit view (≥ 15, Mac ≥ 30); every stage 2 measure still met (tone drag, open of an 8-bit 35 mm scan, pan and zoom, export of a 120 frame, peak memory with a 120 HDRi RAW < 2.5 GB). **The three-frame 120 RAW strip** (Ste's, else the generated one) **and the six-frame 35 mm strip** (generated, *IH2-S2*): peak memory < 2.5 GB; open time, drag rate and export time recorded. Mac the same.
- [x] **Step 4 (done 4 December, Mac half; PC half passed, reported by Ste 6 December; see the stage 3 results file):** The Google Drive round trip once with a converted raw negative, on a copy, with both machines on this branch (*C13*): the conversion, its base source and the trim arrive; the edits files stay hidden.
- [ ] **Step 5:** Ste's acceptance (design 15, row 3): the benchmark passes in his judgement (Task 16). Then Ste says whether he switches to RAW scanning.
- [ ] **Step 6:** The Mac and PC stage reviews, then the independent review of stage 3. Ste then decides on stage 3; merge into `main` on his say-so.

---

## Calls for Ste

Choices the design leaves open. **Ste decided all of them on 28 November**, taking the recommendations of the two reviews (the response file gives each reviewer's view). Each can still be changed before or during the build. The PLAIN version explains each.

| # | Call (as decided) | Where |
|---|---|---|
| C1 | Temperature and tint are the Colour Balance panel's, which comes right after Negative Conversion. The conversion has no second pair; its shadow and highlight balance handle casts from the conversion. | Task 10 |
| C2 | The converted positive is taken as linear Adobe RGB colours (a chosen rendering, checked against SilverFast and real scenes), then goes into the working space. | Task 4 |
| C3 | The print curve: a straight line in log exposure with a soft toe into black, 2.0 decades from black to white, and a soft shoulder that stops highlights about one stop above white. **Contrast pivots at the middle density**: it spreads the tones apart and leaves the middle where it is (×2 at +50, ×½ at −50). Tuned on the benchmark frame and checked on others. | Tasks 4, 16 |
| C4 | Auto's black and white points: each channel's 0.1 % and 99.9 % points of density in the measured area (the user's trim if set, else the frame less the border and holder Auto found), less a 2 % margin. A first recipe, tuned on the benchmark and other scenes. | Tasks 7, 16 |
| C5 | **The trim is set by hand only** (Ste, 28 November: Auto does colour only), on raw negatives and raw slides; never on developed scans (cropping those is stage 7). | Tasks 6, 12 |
| C6 | Souped, redscaled or cross-processed film: the film base is still removed, but nothing else is automatic. It starts from **the roll setting Ste deliberately stored** for that folder (*Use for this roll*) if it fits the film, or else from plain defaults; never from whichever frame was edited last. | Tasks 7, 8, 10 |
| C7 | Three eyedroppers in the conversion: film base, black and white. Black and White set the ends before exposure and contrast; an end that can't be set is refused. Grey is left to Levels and Colour Balance. | Task 11 |
| C8 | No film border found (the raw sample has almost none, and strips and double exposures often have none at the ends): the base comes from the roll setting, or else is estimated from the clearest part of the frame. **Where the base came from is stored**, so the "estimated" badge survives a reopen until the base is set another way. | Tasks 2, 7, 8 |
| C9 | While Auto works (well under a second), the photo shows "Working out the conversion…", not the orange negative; it always ends (answer, failure or a dropped answer). | Task 8 |
| C10 | Auto's result is the photo's starting point: Undo doesn't go back to the negative. **While Auto works, edits wait**, so its answer never lands on a change made after asking. | Task 8 |
| C11 | First Auto: the base and the black and white points; exposure, contrast and the balances at 0. **Auto pressed again keeps exposure, contrast and the balances.** *Detect* redoes the base only. *Reset* gives plain defaults and keeps the base and trim. The panel's off switch shows the raw negative (tone tools still on). | Tasks 7, 10 |
| C12 | Before/after (holding `\`) keeps the conversion, so "before" is the converted photo with no tone tools, not an orange negative. | Task 14 |
| C13 | **Two kinds of preset**: a film stock (the points, balances, exposure and contrast: no base) and a film base (one roll's measured base, with where it came from). Never the trim. | Task 13 |
| C14 | In the thumbnail strip, a raw negative not yet converted shows as the negative, marked; once converted, it shows converted. | Task 8 |
| C15 | Exposure −3 to +3 stops; contrast −100 to +100; the shadow and highlight balance −100 to +100 per colour. Checked on difficult real scans before the merge. | Tasks 2, 10 |
| C16 | Old edits on a raw negative (Ste's raw sample has a curve set while it showed as a negative) **are kept** when it is first converted; Ste can reset them himself (the reviewer: migration never discards saved edits). | Tasks 2, 8 |
| C17 | **Opening a raw negative saves Auto's result** in its edits file (hidden), so Auto never gives different numbers on a later open. A photo that can't be saved gets Auto again on each open. | Task 8 |
| C18 | A preset with no conversion or film-base group is **written in the old format (1)**, so the PC's stage 2 build can still read it. | Task 13 |

## Open items from stage 2

| Item | In this plan? |
|---|---|
| The outside reviewer's Mac speed letter (Instruments, block sizes, reuse balance and encode while Levels is dragged) | Yes, Task 1 (time-boxed; stage 2's sign-off stands) |
| Redscale and Cross-processed ticks (design amended 27 November, not built) | Yes, Tasks 2, 3 |
| Started with a bare file name (`pe-app "x.tif"`), the strip never appears (the folder is taken as the empty path) | Yes, with Task 8: the start-up path is made absolute (`std::path::absolute`) before anything uses it; test `a_relative_start_path_still_lists_the_folder` |
| Decision 103's Levels comparison files are not in the repository | No: Curves' are (`spikes/photoshop-curves`); stays open |
| `stage-2-faster-powers` (decision 196, taken out for S2-FIN1) | No: kept for a later stage; its approximation failed near a black point |
| Ste's stage 3 scans: the benchmark pair, a B&W 16-bit HDR RAW, a souped RAW, a cross-processed scan, **a 120 RAW three-frame strip**, two or three other scenes | Tasks 15, 16, 17 wait for them; everything before Task 15 runs on generated negatives and the one raw sample (35 mm) *(C-M5)* |
| **New: format 4 during the build** *(C13)* | Anything this build saves opens read-only on `main` and on the PC until the PC is on this branch: hand checks use copies; the handover says so (Task 1) |

## Coverage of the design

| Design | Where |
|---|---|
| 4.2 [B] 3b raw negative: negative conversion → working space | Tasks 4, 5 |
| 4.2 [C] 4 geometry: trim border | Tasks 6, 12 (by hand, design 7 amended 28 November) |
| 4.3 a cache after [B] that survives tone edits | Task 5: raw negatives cache before [B]; the conversion is per row and a table look-up, so it needs no tile cache of its own; conversion plans are cached apart from tone; a conversion drag never touches the tile cache |
| 4.3 memory: 8 GB laptop, no full-image float copies | Global Constraints; Tasks 7 (Auto streams), 9 and 17 (peak memory, frame and strip) |
| 4.5 the edit document holds conversion parameters; a slider drag is one undo step | Tasks 2, 10 |
| 5.4 presets: the negative conversion group; Copy from previous photo | Task 13 |
| 6.2 Souped, Redscale, Cross-processed ticks; any of them: no Auto on open, a notice | Tasks 2, 3, 8 |
| 6.3 raw negative: the conversion defines the result; raw scans export Adobe RGB / Gray Gamma 2.2 by default | Tasks 4, 5 (the export default is stage 1's, unchanged) |
| 7 method 1, film base: auto from the edges, eyedropper, preset | Tasks 7, 11, 13 |
| 7 method 2, density per channel | Task 4 |
| 7 method 3, per-channel black and white in density: Auto (percentiles, border ignored), eyedroppers, by hand | Tasks 4, 7, 10, 11 |
| 7 method 4, invert and a print-like curve with exposure and contrast | Task 4 |
| 7 method 5, to the working space; everything after is stage 2's pipeline | Tasks 4, 5 |
| 7 controls: film base, Auto, exposure, contrast, per-channel shadow and highlight balance, temperature/tint | Task 10 (temperature/tint: call C1) |
| 7 nothing corrects itself continuously; Auto once on first open; special film no Auto | Global Constraints; Task 8 |
| 7 film stocks: no database; a saved conversion preset | Task 13 |
| 7 B&W on one channel | Tasks 4, 15 |
| 7 film-border trim: **set by hand** (amended 28 November), kept out of Auto | Tasks 6, 7, 12 |
| 7 benchmark; cross-processed check | Task 16 |
| 11.1 Negative Conversion panel after Film Setup, raw negatives only | Task 10 |
| 11.3 shortcuts | Task 14 |
| 12.1 unit tests, golden renders, sample checks, both machines, Ste's eye | Every task; Task 17 |
| 13 open a 120 HDRi RAW < 6 s; slider drag ≥ 15 (30 Mac); the rest kept; peak memory < 2.5 GB (frame and strip) | Tasks 9, 17 |
| 15 row 3 "done when": benchmark passes; Ste switches to RAW | Tasks 16, 17 |
