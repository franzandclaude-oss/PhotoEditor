# Stage 3: Negative Conversion Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A raw negative from SilverFast HDR/HDRi RAW (colour or black-and-white, 35 mm or 120) opens as a good positive, with its film border trimmed off, close to what SilverFast would have made, and can be adjusted by hand until it matches or beats it, on the Mac and the Windows laptop. When the benchmark frame passes in Ste's judgement, **Ste switches all new scanning to RAW** (design 15, row 3).

**Architecture:** A raw negative's tiles are cached as the scanner recorded them (linear, one value per dye channel, no colour transform). A new **conversion stage** in `pe-engine` runs per row ahead of stage 2's tone stage. Per channel, it divides by the film base, takes density, maps each channel's own black and white points to 0 and 1, and applies a print-like curve with exposure and contrast. A fixed matrix then takes the result into the working space. Every per-channel step depends on the channel's value alone, and a 16-bit scan's values are whole numbers at every pyramid level, so each channel's whole conversion is a **65,536-entry table that equals the f64 reference at every entry** (Task 4 pins this against S2-B1). A conversion drag rebuilds three small tables and re-runs the rows; it never touches the tile cache. One `Develop` (conversion, then tone) serves the screen, export, the stored preview, the histogram and the samples, so they cannot drift apart. The border trim is part of `Geometry`. **Auto** runs once on the worker: it finds the border, reads the film base from it, and sets each channel's black and white points from the picture inside the trim. A document that is not a raw negative skips the conversion entirely, so every stage 2 output stays byte for byte the same.

**Tech Stack:** As stage 2 (Rust 2024, egui/eframe 0.37 on wgpu, lcms2, serde, rayon, blake3). No new crate is expected. Anything new goes through `cargo add`, a licence check, and Ste's OK if it is outside the allow-list.

**Branch:** `stage-3-negative-conversion`, from `main` at `38d00c4` (code `71d216e`: stage 2, merged 28 November 2026, and the hidden edits files, decision 198).

**Reviewed:** not yet. Next: Ste reads the PLAIN version, then an in-house review, then the independent review, before any building (as for stage 2).

**Spec:** `docs/superpowers/specs/2026-11-11-photo-editor-design.md`, sections 4.2 ([B] 3b, [C] 4), 4.3, 4.5, 5.4, 6.2 (amended 27 November), 6.3, 7, 11.1, 12.1, 13 and 15 (row 3). The stage 2 follow-ups: `docs/superpowers/plans/2026-11-14-stage-2-handover.md`, Open items (the outside reviewer's Mac speed letter, 28 November).

## Global Constraints

Carried from stages 1 and 2, unchanged:

- The original scan is never opened for writing, never overwritten, never offered as an export target.
- `pe-io`, `pe-color`, `pe-engine` and `pe-sidecar` do not depend on `pe-app`, `egui`, `wgpu` or any windowing crate.
- No full-image `f32` buffer exists at any time. Float data exists per tile or per row band only.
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
- **Values are always valid.** As `Tone::make_valid` / `Tone::validate` do for tone (stage 2, A1 and R-C5), `Conversion::make_valid` and `Conversion::validate` (Task 2) do for the conversion, and `Trim::make_valid` / `Trim::validate` for the trim. Panels, eyedroppers, Auto, presets and `PhotoState::edit` pass through `make_valid`; reading checks with `validate`, and a failing edits file is corrupt, a failing preset unusable.
- **The golden files are never rewritten.** `golden.rs` writes only the files named in `PE_REGEN_GOLDEN`. Every task that touches rendering ends with `git diff --exit-code crates/pe-engine/tests/golden/` on the five existing files.
- None of Ste's photographs are committed. CI uses generated fixtures. Tests needing `samples/` skip when it is absent.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo deny check licenses` pass before every commit. The Mac runs the four gates before every commit; the PC runs them at each milestone. CI runs only when asked, and only on Windows.
- Pushing: Ste's standing OK covers each finished, checked step on this branch (gates passed, the step's check done), and docs. Merging into `main` needs Ste's say-so after he accepts the stage.

New for stage 3:

- **One pipeline.** `Renderer::develop(doc)` (Task 5) is the only way pixels go from cached tiles to finished values. The five places that apply tone today (`render.rs` display tiles, `sample`, `render_preview`; `export.rs`; `histogram.rs`) all call it.
- **Not a raw negative, no conversion.** `Develop` has no conversion part unless `doc.film.scan_type == RawNegative` and the conversion is on and set. Then exports, previews, display tiles and histograms are byte for byte what stage 2 made (Task 5 pins this with the identity hashes, the golden files and the sample checks).
- **A conversion drag never touches the tile cache.** It rebuilds the conversion tables (at most 3 × 65,536 entries) and re-runs the rows from cached scanner tiles (Task 5, `a_conversion_drag_makes_no_working_tiles`).
- **Auto sets numbers once.** Nothing about the conversion changes by itself after it is set: not on a reopen, not after a switch, not when the folder's memory changes (design 7, decision #22d).
- **Edits files are format 4.** An older build refuses a format 4 file as too new (seen in Task 2, not assumed). Every format 1, 2 and 3 file opens and saves as format 4. **Preset files are format 2**, refused by an older build in the same way.
- Performance targets (design 13), on the Windows laptop: everything stage 2 met stays met; **opening a 120 64 Bit HDRi RAW to its first sharp converted view is under 6 s, Auto included**; **a conversion slider drag at fit view shows at least 15 updates a second (30 on the Mac), measured on the real drag path in the app**. A missed target is reported with the measured number, not relaxed.

## Review Focus

Inputs the design implies but its own examples don't show, most likely first. Each is pinned by a named test.

1. **Ste's existing format 3 edits files.** They open with no conversion set and save as format 4, with nothing else changed. The raw sample's own edits file (saved while the raw was shown as a negative) gets Auto once on its next open, because its conversion was never set. → Task 2 `a_format_3_file_written_by_the_stage_2_code_opens_and_saves_as_format_4`; Task 8 `a_raw_negative_with_no_conversion_set_gets_auto_once`.
2. **A conversion section from elsewhere that makes no sense**: a base of 0 or 2, `NaN`, black above white, exposure 1e30, a trim outside the scan or of zero size. Refused while read; fixed by `make_valid` in the app. → Task 2 `conversion_values_out_of_range_make_the_file_corrupt`, `a_trim_outside_the_scan_makes_the_file_corrupt`.
3. **The table against the reference** at every one of the 65,536 inputs of every channel, for settings at every extreme (base at its smallest and largest, black and white at their closest, exposure and contrast at their ends). → Task 4 `the_table_is_the_reference_at_every_input`.
4. **Pixels the maths divides by or takes the log of nothing**: 0, values brighter than the base (density below zero), the base itself, 65,535. Always finite; the result never runs backwards as the input rises. → Task 4 `conversion_is_finite_and_monotone_everywhere`.
5. **Everything that is not a raw negative is unchanged**: the five golden files, the identity hashes and the sample checks pass unchanged. → Task 5 `no_conversion_leaves_every_stage_2_output_alone`.
6. **Screen and export disagree**: the same pixel of a converted raw negative comes out exactly the same through a display tile (Little CMS path) and through export. → Task 5 `screen_and_export_agree_with_a_conversion`.
7. **A conversion drag fills the cache**: a hundred drag steps add no working tile. → Task 5 `a_conversion_drag_makes_no_working_tiles`.
8. **A trim with every turn**: every output pixel is exactly one source pixel inside the trim, at every level; the export, the stored preview and the histogram are of the trimmed picture; with no trim, nothing changes. → Task 6 `trim_and_turn_map_every_pixel_once`, `the_export_and_preview_are_the_trimmed_picture`, `no_trim_changes_nothing`.
9. **Auto on frames it can't read well**: a frame with no border (as Ste's raw sample nearly is), a flat grey frame, a frame of pure black. Auto always gives a valid conversion, says when it had to estimate the base, and never divides by nothing. → Task 7 `auto_recovers_a_known_negative`, `auto_without_a_border_estimates_and_says_so`, `auto_on_a_flat_frame_is_valid`.
10. **Auto's answer arrives late**: after a switch to another photo or version, after Undo, after the user has already changed something. → Task 8 `a_late_auto_after_a_switch_is_dropped`, `auto_after_a_user_edit_is_one_undo_step`.
11. **Souped, redscaled or cross-processed film never gets Auto on open**, whether the tick came from the user, the folder's memory, a preset or "Copy from previous photo". → Task 8 `special_film_never_auto_converts_on_open`.
12. **A film stock preset applied to another frame of the roll**: the base travels, the trim does not; a preset file that is not one is listed as unusable. → Task 13 `a_film_stock_preset_keeps_the_base_not_the_trim`, `bad_preset_files_are_refused` (extended).
13. **The histogram after a conversion or trim change**: it is redrawn, and counts only what is inside the trim. → Task 10 `a_conversion_change_redraws_the_histogram`; Task 6 `histogram_counts_only_inside_the_trim`.
14. **Conversion eyedroppers at the extremes** (a black pixel, a pixel brighter than the base, a pixel equal to the base, the holder's opaque edge): always a valid conversion. A sample that arrives after Esc or a switch makes no edit. → Task 11 `conversion_eyedroppers_at_the_extremes_stay_valid`, `a_base_sample_after_a_switch_makes_no_edit`.
15. **A black-and-white raw negative** stays one channel from cache to export, and is written grey when asked. → Task 15 `a_bw_raw_negative_is_one_channel_everywhere`.

## First milestone: a raw negative opens as a positive

Stage 2's pattern worked: the engine end to end, measured on the real drag path, before any panel. Tasks 1 to 9 deliver it:

- the Mac speed follow-up carried from stage 2 is settled first (Task 1), so the tone stage the conversion feeds is in its final form;
- the edits file holds the new settings (Tasks 2 and 3);
- the conversion maths, the one develop path and the trim exist in the engine, with every stage 2 output unchanged (Tasks 4 to 6);
- Auto works out a conversion and runs once when a raw negative opens (Tasks 7 and 8);
- conversion redraw speed is measured on the real drag path, and made fast enough, before the panel is built (Task 9).

**Milestone check (end of Task 9):** on both machines, Ste:
1. opens `64_Bit_HDRi_RAW.tif` and sees a positive, border trimmed, in under 6 s on the laptop;
2. ticks Souped on a copy and reopens it: no Auto, the notice says why;
3. exports and reopens;
4. says whether Auto alone looks like a fair starting point.

Billy reads the open-to-sharp time and the conversion drag rate (`--debug`, `redraw_bench`). Problems found here are fixed before Task 10.

## File Structure

```
crates/pe-engine/src/
  convert/
    mod.rs          Conversion (the settings), validate, make_valid, neutral; is_set
    reference.rs    the f64 reference, one channel at a time
    plan.rs         ConversionPlan: the three tables and the matrix; apply, trace
    auto.rs         the border finder, the film base, the percentiles; AutoResult
  develop.rs        Develop: Option<ConversionPlan> then Option<ToneStage>; apply, trace
  geometry.rs       (modified) Trim; Placed (geometry at one pyramid level)
  render.rs         (modified) scanner tiles for raw negatives; develop(); every caller through it
  histogram.rs      (modified) through develop(); counts inside the trim
  export.rs         (modified) through develop(); trimmed size
  input_profile.rs  (modified) RawNegativeNotConverted goes; new notices
  doc.rs            (modified) FilmSetup ticks; EditDoc.conversion; same_*_input
  classify.rs       (modified) redscale and cross-processed from the folder
crates/pe-color/src/transform.rs   (modified) ToWorking::matrix_of for a linear matrix profile
crates/pe-sidecar/src/{format.rs,migrate.rs}   (modified) format 4; the 3 → 4 arm; conversion and trim checks
crates/pe-sidecar/tests/data/format3_stage2.pedit   (new) written by the stage 2 code
crates/pe-app/src/
  panels/
    conversion.rs   the Negative Conversion panel
    film_setup.rs   (modified) Redscale and Cross-processed
  trim_tool.rs      the trim on the image: handles, Enter, Esc
  tools.rs          (modified) the conversion eyedroppers
  session.rs, photo_state.rs, session/presets.rs   (modified) Auto on open; the roll's conversion; copy from previous
  export/folder_memory.rs   (modified) the roll's conversion and base
  settings_presets.rs   (modified) Group::Conversion; format 2
  worker.rs         (modified) Job::Auto; samples carry scanner values
  before_after.rs, shortcuts.rs, notices.rs, app.rs, debug.rs   (modified)
  examples/redraw_bench.rs   (modified) conversion drags; open-to-sharp of a raw negative
crates/pe-engine/tests/
  convert.rs        engine conversion tests
  golden/           two new conversion golden files (the five existing ones untouched)
spikes/silverfast-benchmark/   the benchmark comparison (not a workspace member)
docs/superpowers/plans/2026-11-28-stage-3-handover.md (+ -PLAIN.md)   started in Task 1
```

---

### Task 1: The Mac speed follow-up (carried from stage 2)

The outside reviewer's letter of 28 November, after S2-FIN1. The Mac's `Lots.tif` five-tool drag is 28.6 a second against 30 (accepted, decision 164). **Measure first; change nothing until the measurement says where the time goes. Time-boxed: if nothing bit-identical reaches 30 within the box, stop and give Ste the numbers.**

**Files:** `crates/pe-engine/src/tone/stage.rs`, `crates/pe-engine/src/render.rs`, `crates/pe-app/examples/redraw_bench.rs`; the stage 3 handover (new).

- [ ] **Step 1:** Start `docs/superpowers/plans/2026-11-28-stage-3-handover.md` and its PLAIN version, copying the stage 2 handover's sections (state, decisions numbered from 199, Open items, On the PC). Commit: `docs: stage 3 handover`.
- [ ] **Step 2:** Profile the `Lots.tif` five-tool drag with Instruments (Time Profiler, `xctrace record --template 'Time Profiler' --launch -- target/release/examples/redraw_bench …`), release build with debug symbols (`CARGO_PROFILE_RELEASE_DEBUG=true`). Record where the time goes, by function, in the results file. No code change.
- [ ] **Step 3:** Try the row block size (decision 194's 64 pixels) at 32, 128 and 256. Keep a size only if the drag is quicker on three runs each, the output identical (hash of every display tile of the bench).
- [ ] **Step 4:** The letter's main suggestion: **while Levels is dragged, the balance and encode before it don't change.** Cache, per display tile, the encoded values at Levels' input for the current balance (keyed by the tile, the balance and the input profile), so each drag step starts from Levels. Bounded: one generation of tiles, freed when the drag ends. Test first: `levels_drag_reuses_the_encoded_input` (the second step of a Levels-only drag encodes nothing; the tiles are byte-identical to the uncached path, compared by hash over a 20-step drag on every stage 2 test tone).
- [ ] **Step 5:** Measure again (`redraw_bench`, three runs, on battery and on mains). Record before and after. If 30 is reached and every output is identical: decision 199, commit `perf(tone): reuse the encoded Levels input while Levels is dragged`. If not: record it, keep only what is identical and quicker, and put the numbers to Ste.
- [ ] **Step 6:** One Opus check of the change; fixes; push.

---

### Task 2: The edits file, format 4: film ticks, conversion and trim

**Files:** `crates/pe-engine/src/doc.rs`, `crates/pe-engine/src/convert/mod.rs` (new), `crates/pe-engine/src/geometry.rs`, `crates/pe-sidecar/src/{format.rs,migrate.rs}`, `crates/pe-sidecar/tests/data/format3_stage2.pedit` (new), `crates/pe-sidecar/tests/`.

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
    /// No Auto on open; a notice says why (design 6.2, 7).
    pub fn colour_intended(&self) -> bool { self.souped || self.redscale || self.cross_processed }
}
pub struct EditDoc { /* as now */ pub conversion: Option<Conversion> }  // None: never worked out

// convert/mod.rs
#[serde(default)] pub struct Conversion {
    pub on: bool,                      // true. Off: the raw negative as the scanner recorded it (call C11)
    pub base: [f32; 3],                // the film base, linear scanner value per channel, BASE_MIN..=1.0 (grey: channel 0)
    pub shadows: [f32; 3],             // density above the base that becomes black, per channel, 0.0..=DENSITY_MAX
    pub highlights: [f32; 3],          // density above the base that becomes white, shadows + MIN_SPAN..=DENSITY_MAX
    pub shadow_balance: [f32; 3],      // -100..=100, 0; ±100 moves that channel's black point ±BALANCE_DENSITY
    pub highlight_balance: [f32; 3],   // -100..=100, 0
    pub exposure: f32,                 // stops, -3.0..=3.0, 0
    pub contrast: f32,                 // -100..=100, 0
}
pub const BASE_MIN: f32 = 1.0e-4;      // 4 decades below full scale
pub const DENSITY_MAX: f32 = 4.0;
pub const MIN_SPAN: f32 = 0.05;
pub const BALANCE_DENSITY: f32 = 0.2;
impl Conversion {
    /// Base kept; black at 0.1 and white at 2.0 above it in every channel; nothing else (call C6).
    pub fn neutral(base: [f32; 3]) -> Self;
    pub fn validate(&self) -> Result<(), ConversionError>;   // on the read grid: 1e-4 for base, 1e-3 for densities
    pub fn make_valid(&mut self);   // non-finite → default; clamp; order black below white with MIN_SPAN; balance kept inside so the black stays MIN_SPAN under the white
}

// geometry.rs
#[serde(default)] pub struct Geometry { pub quarter_turns: u8, pub trim: Option<Trim> }
/// The part of the scan kept, in level 0 source pixels (unturned), half-open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trim { pub x0: u32, pub y0: u32, pub x1: u32, pub y1: u32 }
impl Trim {
    pub fn validate(&self, scan_w: u32, scan_h: u32) -> Result<(), TrimError>;   // inside the scan; at least MIN_TRIM_SIDE (64) each way
    pub fn make_valid(&mut self, scan_w: u32, scan_h: u32);
}
```

`EditDoc` keeps `PartialEq` (not `Eq`, R-C15). `Trim` is checked against the scan's size when an edits file is matched to its scan (the sidecar alone doesn't know the size; it holds the fingerprint, whose dimensions are used).

- [ ] **Step 1: The fixture.** On `main` (`71d216e`), a throwaway test writes `format3_stage2.pedit` with the stage 2 code: a raw negative with tone set (Levels, Curves points, saturation) and two versions. Commit it with the README line saying how it was made (as `format2_stage1.pedit`).
- [ ] **Step 2: The failing tests** (`crates/pe-sidecar/tests/format4.rs`):
  - `a_format_3_file_written_by_the_stage_2_code_opens_and_saves_as_format_4`: loads, `conversion` is `None`, `trim` is `None`, the three ticks are false, tone and versions equal; saved, it is format 4 and loads back equal.
  - `format_1_and_2_files_still_open` (the two existing fixtures, through to format 4).
  - **The older build's refusal, seen, not assumed** (as stage 2's R-C13): after Step 4, in a worktree of `main` at `71d216e`, copy in a format 4 file written by the new code, run the stage 2 sidecar code against it, and record in the handover that it is refused as too new and the photo opens read-only (`photo_state.rs`, the "made by a newer version" path).
  - `conversion_values_out_of_range_make_the_file_corrupt`: base 0, base 2, `NaN` in each field, black above white, a span under `MIN_SPAN`, balance 1000, exposure 1e30, contrast −1e30. Each one alone.
  - `a_trim_outside_the_scan_makes_the_file_corrupt`: x1 past the width, zero size, x0 > x1, a side under 64.
  - `make_valid_makes_every_conversion_valid`: 10,000 random conversions (fixed seed, every field drawn from −1e6..1e6, `NaN` and infinities mixed in) pass `validate` after `make_valid`, and a valid one is unchanged by it.
  - `every_conversion_the_editor_can_make_is_valid`: the panel's own steps (Task 10's step sizes) at every extreme.
- [ ] **Step 3:** Run them: FAIL (the fields don't exist).
- [ ] **Step 4:** Implement: the fields, `FORMAT_VERSION = 4`, the 3 → 4 arm in `migrate.rs` (nothing to move: the new fields take their defaults), the checks in the reader (bounded as before: the conversion's arrays are fixed-size, so nothing grows).
- [ ] **Step 5:** PASS; the four gates; golden files unchanged. Commit: `feat(sidecar): edits files format 4 (film ticks, conversion, trim)`.

---

### Task 3: Redscale and Cross-processed in the app

**Files:** `crates/pe-engine/src/classify.rs`, `crates/pe-engine/src/input_profile.rs`, `crates/pe-app/src/panels/film_setup.rs`, `crates/pe-app/src/session.rs` (`remember_film`), `crates/pe-app/src/notices.rs`, `crates/pe-app/tests/remembered_film.rs`.

- [ ] **Step 1: Failing tests.**
  - `classify` takes `redscale` and `cross_processed` from the folder default as it takes `souped` (`classify_takes_every_tick_from_the_folder`).
  - `remember_film` writes the folder memory when any of the three ticks, or the film, changes (`ticking_redscale_is_remembered_for_the_folder`, `ticking_cross_processed_is_remembered_for_the_folder`). Today it compares only `film` and `souped` (`session.rs` about line 1800).
  - The notice: a new `Notice::ColourKeptAsShot` replaces the Souped badge, naming which ticks are on ("Souped and redscaled: colour kept as shot, no automatic correction"). `notice_names_every_tick`.
  - The panel offers the three ticks side by side; more than one can be ticked (`film_setup_offers_three_ticks`).
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): Redscale and Cross-processed ticks (design 6.2, amended 27 November)`.

---

### Task 4: The conversion maths

**Files:** `crates/pe-engine/src/convert/{reference.rs,plan.rs}` (new), `crates/pe-color/src/transform.rs`, `crates/pe-engine/tests/convert.rs` (new).

For one channel `c`, from a linear scanner value `v` (0..=1) to a linear positive value, in f64:

```
v'  = max(v, V_FLOOR)                         V_FLOOR = 0.5 / 65535 (half the smallest step: 0 stays finite)
d   = log10(base_c / v')                      density above the base; below 0 where the pixel is brighter than the base
lo  = shadows_c    + shadow_balance_c    / 100 × BALANCE_DENSITY
hi  = highlights_c + highlight_balance_c / 100 × BALANCE_DENSITY      (make_valid keeps hi − lo ≥ MIN_SPAN)
t   = clamp((d − lo) / (hi − lo), T_MIN, T_MAX)        T_MIN = −1, T_MAX = 4: 0 is black, 1 is white
R   = RANGE × 2^(contrast / 50)               RANGE = 2.0 decades (call C3): the print's contrast
L   = (10^(R × (t − 1)) − 10^(−R)) / (1 − 10^(−R)) × 2^exposure
```

`t = 0` gives exactly 0 and `t = 1` gives exactly `2^exposure`; `L` rises with `t`, and `t` rises with density, so a denser (darker) negative gives a brighter positive: the inversion is in the density. The shape is a straight line in log exposure with a soft toe into black (a print's curve, call C3). Above white it keeps rising (the working space is unbounded; the output clips), bounded by `T_MAX`.

The three channels' `L` are then taken as **linear Adobe RGB** (call C2, as for raw slides) and multiplied into the working space by the matrix that `ToWorking::new(&IccProfile::linear_adobe_rgb(), Ch::Rgb)` applies. New in `pe-color`: `ToWorking::matrix_of(profile) -> Option<[[f64; 3]; 3]>`, read off the transform from the three unit inputs; `None` unless the profile is a linear matrix profile. A grey raw negative's one `L` is linear grey: no matrix.

```rust
pub struct ConversionPlan { tables: [Box<[f32; 65536]>; 3] /* one for grey */, matrix: Option<[[f32; 3]; 3]>, channels: u8 }
impl ConversionPlan {
    pub fn new(conv: &Conversion, channels: u8) -> Option<Arc<Self>>;   // None when !conv.on
    /// Scanner values from cached tiles (every one is k / 65535 for a whole k, Task 5) to working values.
    pub fn apply(&self, scanner: &[f32], working: &mut [f32]);
    /// The same, in f64 through the reference, for a value that may lie between steps (an averaged sample).
    pub fn trace(&self, scanner: &[f32]) -> ConversionTrace;   // { scanner, density, t, out }
}
#[doc(hidden)] pub fn reference_channel(conv: &Conversion, c: usize, v: f64) -> f64;
```

**Why the table is exact, and where it is used (against S2-B1).** A 16-bit raw negative's samples are whole numbers 0..=65535 at level 0, and the reduced levels of a linear scan are averaged as whole numbers and stored as whole numbers (`linearize.rs`: "integers are averaged directly"; `pyramid.rs`). Task 5 caches them as `k as f32 / 65535.0`, and `(x × 65535.0).round()` gives `k` back for every `k` (pinned in Task 5). So `apply` only ever sees the 65,536 values the table was made for, and each entry is the reference worked out in f64 and rounded once to f32: `apply` gives exactly what the reference would, rounded once. An 8-bit raw negative (none is known; possible in principle) is cached as `k × 257 / 65535`, on the same grid. Anything off the grid (an averaged eyedropper sample) goes through `trace`, which uses the reference itself. `apply` checks the grid in debug builds.

- [ ] **Step 1: Failing tests** (`crates/pe-engine/tests/convert.rs`):
  - `the_table_is_the_reference_at_every_input`: for 40 conversions (every field at its ends and middle, grey and colour, balance and exposure and contrast at their ends), all 65,536 inputs of every channel: `apply` equals `reference_channel` rounded to f32, bit for bit, before the matrix; and after the matrix, equals the f64 matrix product rounded once, within 1 ulp of f32.
  - `conversion_is_finite_and_monotone_everywhere`: every input, every one of those conversions: finite; non-decreasing in `v`'s density (strictly where `t` is inside its clamp).
  - `the_ends_land_where_they_should`: `v = base × 10^(−lo)` gives 0; `v = base × 10^(−hi)` gives `2^exposure`; checked in f64 to 1e-12.
  - `the_matrix_is_the_profile`: `matrix_of(linear_adobe_rgb)` times 1,000 random triples equals `ToWorking::apply_u16` on them within 1e-6; `matrix_of(srgb)` is `None`.
  - `the_plan_is_small_and_quick_to_build`: under 1 MB (three tables of 256 KB), built in under 10 ms on the Mac in release (the drag rebuilds it every step).
  - `off_is_no_plan`: `ConversionPlan::new` with `on: false` is `None`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement `reference.rs` (the f64 formula, nothing else), `plan.rs` (the tables built from it, in parallel across the three channels), `matrix_of`. **Step 4:** PASS; gates. Commit: `feat(engine): the negative conversion maths, exact on the 16-bit grid`.

---

### Task 5: Scanner tiles and one develop path

**Files:** `crates/pe-engine/src/develop.rs` (new), `crates/pe-engine/src/render.rs`, `crates/pe-engine/src/histogram.rs`, `crates/pe-engine/src/export.rs`, `crates/pe-engine/src/input_profile.rs`, `crates/pe-engine/tests/{convert.rs,golden.rs,samples.rs}`.

Today a raw negative's working tile is its scanner values through linear Adobe RGB into ProPhoto (`input_profile.rs` line 52), cached under the profile's hash. The conversion works per **dye** channel, so it must come before any matrix. From this task:

- **What the cache holds for a raw negative:** its scanner values, `k as f32 / 65535.0` (`k / 255` scaled likewise for 8 bits), no colour transform, under `CacheKey { input: SCANNER_LINEAR, .. }` (a fixed hash no profile can have). For every other scan, the cache is as it was.
- **What runs per row:** `Develop::apply`: the conversion (when there is one), then the tone stage (when there is one). The tone stage is unchanged.
- **The conversion off, or not yet set** (a raw negative before Auto, or with the panel's switch off): the raw negative as stage 2 showed it, by the same scanner tiles and the matrix alone (no tables). The same picture as stage 2's to within the matrix's rounding (`the_negative_view_is_as_before`, within one 16-bit step).

```rust
pub struct Develop { conversion: Option<Arc<ConversionPlan>>, matrix_only: Option<[[f32; 3]; 3]>, tone: Option<Arc<ToneStage>>, in_channels: u8 }
impl Develop {
    pub fn apply(&self, cached: &[f32], out: &mut [f32]);   // in_channels in, out_channels() out
    pub fn trace(&self, cached: &[f32]) -> DevelopTrace;     // { conversion: Option<ConversionTrace>, tone: ToneTrace }
    pub fn out_channels(&self) -> u8;
    pub fn is_identity(&self) -> bool;
}
impl Renderer {
    /// The develop for `doc` on this scan; the last two kept, as tone stages are (B2), built under the lock (A11).
    pub fn develop(&self, doc: &EditDoc) -> Arc<Develop>;
}
```

`display_tile_and_path_with`, `sample`, `render_preview`, `count_histograms` and `export` (the five places that call `tone_stage` today) call `develop` instead. `tone_stage` stays for the tone-only paths that need it (the Levels-input histogram, Task 1's cache) and is called from `develop`.

- [ ] **Step 1: Failing tests.**
  - `no_conversion_leaves_every_stage_2_output_alone`: the identity hashes of `golden.rs` (`identity_outputs`), the five golden files, and for the stage 2 tone cases, every display tile hashed: unchanged. (The existing tests stay; this one adds the display-tile hashes for a raw positive and a developed scan.)
  - `a_raw_negatives_cached_values_are_whole_steps`: every value of every cached tile of a generated 16-bit raw negative, at every level, times 65,535 is a whole number, and `round` gives it back exactly.
  - `screen_and_export_agree_with_a_conversion`: a generated raw negative with a conversion and tone set; on the Little CMS screen path (S2-M5), the display tile's pixels equal the export's 8-bit pixels at the same places, byte for byte.
  - `a_conversion_drag_makes_no_working_tiles`: draw the visible tiles once; then 100 conversion steps (exposure −3 to 3), each drawing every visible tile: `working_tiles_made` stays where it was.
  - `the_negative_view_is_as_before`.
  - `samples.rs`: `64_Bit_HDRi_RAW.tif` still opens and classifies as `RawNegative`; its notice changes in Task 8 (until then, the old one).
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; release golden and samples; `git diff --exit-code crates/pe-engine/tests/golden/`. Commit: `feat(engine): raw negatives cached as scanned; one develop path for every output`.
- [ ] **Step 5:** One Opus check (the five call sites, the cache key, the grid). Fixes; push.

---

### Task 6: The trim in the geometry

**Files:** `crates/pe-engine/src/geometry.rs`, `render.rs`, `histogram.rs`, `export.rs`; `crates/pe-app/src/view/viewer.rs`, `export/window.rs`, `worker.rs`, `tools.rs`; `crates/pe-app/examples/redraw_bench.rs`.

`Geometry::output_size`, `source_of` and `output_of` take one level's width and height and know nothing of levels. A trim is in level 0 pixels, so it needs the level. New:

```rust
/// The geometry as it lies at one pyramid level: the trim mapped to the level, then the turn.
pub struct Placed { trim: (u32, u32, u32, u32) /* at this level */, turns: u8 }
impl Geometry {
    /// `level0`: the scan's size; `level`: the level's number and size.
    pub fn placed(&self, level0: (u32, u32), level: u8, size: (u32, u32)) -> Placed;
}
impl Placed {
    pub fn output_size(&self) -> (u32, u32);
    pub fn source_of(&self, x: u32, y: u32) -> (u32, u32);   // in the level's own pixels
    pub fn output_of(&self, x: u32, y: u32) -> Option<(u32, u32)>;  // None outside the trim
}
```

At level `n` the trim is `x0 >> n`, `y0 >> n`, `ceil(x1 / 2^n)`, `ceil(y1 / 2^n)`, clamped to the level's size: the kept part at every level holds every pixel that touches the kept part at level 0 (at most one pixel more each side at a reduced level, which design 4.3 allows below 100 %).

Every caller of the three old functions moves to `placed` (nine `source_of` calls; `output_size` in `render.rs`, `export.rs`, `viewer.rs`, `export/window.rs`, `worker.rs`, `redraw_bench.rs`). The old functions stay private to `geometry.rs`. The histogram counts only the kept part; the stored preview and the export are of the kept part; the export window's size line shows the kept size.

**For which scans** (call C5): a trim is set by Auto for raw negatives, and can be set by hand on raw negatives and raw positives. A developed scan never has one (free cropping is stage 7).

- [ ] **Step 1: Failing tests.**
  - `no_trim_changes_nothing`: for 500 random sizes (1 × 1 up to 23,651 wide), each turn and each level, `placed` with no trim gives what the old functions gave, pixel for pixel; and the identity hashes, golden files and display tiles of Task 5's test are unchanged.
  - `trim_and_turn_map_every_pixel_once`: for random trims and every turn and level, every output pixel's source lies inside the level's trim, no two output pixels share a source, and `output_of(source_of(p)) == Some(p)`.
  - `the_export_and_preview_are_the_trimmed_picture`: export of a trimmed, turned generated scan equals the same rectangle cut from the untrimmed export, byte for byte; the stored preview's size is the trimmed size, scaled.
  - `histogram_counts_only_inside_the_trim`: a scan whose border is pure red and whose inside is pure grey has no red in its histogram once trimmed.
  - `a_sample_is_inside_the_trim`: an eyedropper square at the trimmed picture's edge reads only kept pixels.
- [ ] **Step 2:** FAIL. **Step 3:** Implement; move every caller. **Step 4:** PASS; release golden and samples unchanged. Commit: `feat(engine): the film-border trim in the geometry`. **Step 5:** One Opus check; fixes; push.

---

### Task 7: Auto

**Files:** `crates/pe-engine/src/convert/auto.rs` (new), `crates/pe-engine/src/render.rs` (`Renderer::auto_conversion`), `crates/pe-engine/tests/convert.rs`, `crates/pe-testkit/src/lib.rs` (a generated negative).

```rust
pub struct AutoResult {
    pub conversion: Conversion,          // valid
    pub trim: Option<Trim>,              // None when no border was found
    pub base_from: BaseFrom,             // Border | FolderBase | Estimated
}
pub enum BaseFrom { Border, FolderBase, Estimated }
impl Renderer {
    /// On the worker, from the reduced level nearest 1,000 pixels on the long side.
    /// `folder_base`: the base last used for this folder's film (the roll), if any.
    /// `align`: false for souped, redscaled or cross-processed film: base and trim only, the rest neutral (call C6).
    pub fn auto_conversion(&self, doc: &EditDoc, folder_base: Option<[f32; 3]>, align: bool) -> Result<AutoResult, EngineError>;
}
```

**1. The border.** On the chosen level, in density from a provisional base (the level's 99.9th percentile of transmission per channel: the clearest film), the mean density of each column over the middle half of the rows, and of each row over the middle half of the columns. From each edge inwards: the film border is the run where the mean density stays within `REBATE_BAND` (0.08) of its lowest; the holder outside it (opaque, or no film) is the run of very high or very low transmission before it. The picture starts where the density rises above the border's by `EDGE_STEP` (0.15) and stays above it for `EDGE_RUN` (8) lines. Each side is found on its own; a side with no border found is the scan's edge. The trim is pulled `TRIM_MARGIN` (1 % of the side) inside the edges found, scaled to level 0, and made valid. **No side found:** `trim: None`.
**2. The base.** The median, per channel, of the film border pixels found (at least 2,000 of them). Fewer, or none: the folder's base if given (`FolderBase`), otherwise the 99.9th percentile of transmission per channel inside the frame (`Estimated`, with the notice of call C8).
**3. The black and white points** (`align` only). Inside the trim (or the whole frame without one), less a further 2 % margin, the density per channel, from a 4,096-bin histogram over 0..DENSITY_MAX: `shadows_c` = the 0.1st percentile, `highlights_c` = the 99.9th (call C4); then `make_valid`. Without `align`: `Conversion::neutral(base)`.

Exposure, contrast and the balances are 0 in Auto's result (call C11: Auto sets the points; the user's adjustments come after).

- [ ] **Step 1: The generated negative** (`pe-testkit`): `negative(width, height, base, border_px, holder_px, scene)`: a scene of known linear values (a grey ramp, three colour patches, noise of known spread) made into a negative with a known base and density curve per channel, a film border of `border_px` and a holder of `holder_px` (opaque) round it, 16-bit, untagged, with SilverFast's `Negative=Yes`, `Gamma=1` XMP.
- [ ] **Step 2: Failing tests.**
  - `auto_recovers_a_known_negative`: base within 1 %; trim within 2 pixels of the level's scaled border plus the margin on each side; converted, the grey ramp is neutral (the three channels within 2 % of each other at every step) and runs from black to white.
  - `auto_without_a_border_estimates_and_says_so`: `border_px = 0`: `trim: None`, `base_from: Estimated`; with a folder base given, `FolderBase` and that base.
  - `auto_on_a_flat_frame_is_valid`: a flat grey frame, a pure black frame, a pure white frame, a 64 × 64 frame: a valid conversion every time, no panic, no division by zero.
  - `auto_without_align_keeps_the_film_colour`: `align: false` gives `neutral(base)`, whatever the scene.
  - `auto_is_quick`: under 300 ms in release on the Mac for a 120-sized generated negative (8,000 × 10,000 at level 0; the level used is about 1,000).
  - `samples.rs` (when `samples/` is there): on `64_Bit_HDRi_RAW.tif`, Auto gives a valid result in under 1 s; its trim and base source are written out for Billy to look at (no expected value: the sample's border is thin and uneven).
- [ ] **Step 3:** FAIL. **Step 4:** Implement. **Step 5:** PASS; gates. Commit: `feat(engine): Auto: the border, the film base, the black and white points`. **Step 6:** One Opus check; fixes; push.

---

### Task 8: Opening a raw negative

**Files:** `crates/pe-app/src/{worker.rs,session.rs,photo_state.rs,notices.rs}`, `crates/pe-app/src/export/folder_memory.rs`, `crates/pe-engine/src/input_profile.rs`, `crates/pe-engine/tests/samples.rs`, `crates/pe-app/tests/opening_raw.rs` (new).

- **When Auto runs:** once, when a raw negative is open whose current version has `conversion: None`. That is: a first open (no edits file), and the first open since this stage of an edits file saved before it (Review Focus 1). Never otherwise (Global Constraints).
- **What it does:** `Job::Auto { photo, version, doc_revision, folder_base, align }` on the worker; `align` is `!doc.film.colour_intended()`. Souped, redscaled or cross-processed film (call C6): the conversion is the folder's remembered conversion for that film if there is one, otherwise `neutral(base)`; the base is Auto's in either case unless the remembered conversion has one.
- **The answer** carries the photo, the version and the document's revision it was asked for (stage 2's late-reply rule). Dropped if the photo or version changed. If the document is still the one it was asked for: applied as the photo's **starting point**: no undo step, the same as the fresh document, saved by the next save (call C10). If the user has changed anything since: applied as **one undo step** named "auto conversion", conversion and trim only, over what the user did.
- **First view** (call C9): until the answer lands, the photo shows "Working out the conversion…" over the grey of the empty viewer, not the orange negative. The answer comes from a reduced level, so the first converted view follows within Task 7's time.
- **Notices.** `Notice::RawNegativeNotConverted` goes. New: `BaseEstimated` ("No film border found: the film base was estimated. For the best colour, pick it with the film-base eyedropper in Negative Conversion"), shown until the base is set by hand or a preset; and Task 3's `ColourKeptAsShot`.
- **The folder memory** (`FolderMemory`) gains `conversion: Option<Conversion>`: the last conversion set on a photo of this folder (the roll) by hand, by a preset or by Copy. Written by the worker, as the film is. Used for souped/redscaled/cross-processed film as above, and for its base as `folder_base`.
- **The start-up path** (stage 2 open item): a scan named on the command line is made absolute (`std::path::absolute`) before anything uses it, so the strip lists its folder however it was named.
- **Thumbnails** (call C14): a raw negative's thumbnail in the strip shows the negative until the photo has been opened once; after that, its stored preview (converted) as for any edited scan.

- [ ] **Step 1: Failing tests** (`opening_raw.rs`, on the test `World` of `persistence.rs`, with Task 7's generated negative):
  - `a_raw_negative_opens_converted`: no edits file: after the worker answers, the document has a conversion and a trim; `can_undo()` is false; the first save holds both.
  - `a_raw_negative_with_no_conversion_set_gets_auto_once`: from `format3_stage2.pedit`'s raw negative: Auto runs; its tone is kept; reopened, Auto does not run again.
  - `auto_runs_once_only`: reopen, switch away and back, new version (a copy), Undo past the start: no second Auto.
  - `a_late_auto_after_a_switch_is_dropped`: the answer held, the user switches photo, released: the other photo is untouched, and the first photo, reopened, asks again.
  - `auto_after_a_user_edit_is_one_undo_step`: answer held, user turns the photo, released: one undo step "auto conversion"; Undo leaves the turn.
  - `special_film_never_auto_converts_on_open`: souped, redscaled, cross-processed, each from the user's tick (on a raw negative opened afterwards), from the folder's memory, from a preset applied before the first open of another frame, and by Copy from previous: `align` is false every time; with the folder's conversion remembered, that conversion is used.
  - `the_base_estimated_notice_shows_and_goes`.
  - `a_relative_start_path_still_lists_the_folder`.
  - `samples.rs`: `64_Bit_HDRi_RAW.tif`'s notice is no longer `RawNegativeNotConverted`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates; golden and samples. Commit: `feat(app): Auto when a raw negative opens; the roll's conversion for special film`. **Step 5:** One Opus check; fixes; push.

---

### Task 9: Conversion redraw on the real drag path (before any panel)

**Files:** `crates/pe-app/examples/redraw_bench.rs`, `crates/pe-app/src/debug.rs`, the results file.

- [ ] **Step 1:** `redraw_bench` gains `--raw <scan>` and conversion drags (exposure −3 → 3 over 100 steps; contrast; one channel's black point), and an open-to-sharp run for a raw negative that includes Auto (`--open-raw`). `--debug`'s readout counts conversion drags like tone drags.
- [ ] **Step 2:** Mac: the raw sample and a generated 120-sized negative: edits drawn a second during each drag, with and without tone set; the plan's build time per step; open to first sharp converted view. Record in `2026-11-28-stage-3-results.md` (new; and PLAIN).
- [ ] **Step 3:** If a drag is under target (30 on the Mac), look at where the time goes before changing anything; the table build runs on the three channels in parallel already, and a drag step of the same conversion values reuses the plan (the last two kept). Any change keeps every output identical (hash of every tile).
- [ ] **Step 4: PC step** (handover): the gates, golden, samples, and the same bench on the laptop (target 15; open to sharp under 6 s with a 120 HDRi RAW; Ste's 120 RAW if supplied by then, else the generated one).
- [ ] **Step 5: The milestone check** (above), with Ste, on both machines.

---

### Task 10: The Negative Conversion panel

**Files:** `crates/pe-app/src/panels/conversion.rs` (new), `crates/pe-app/src/app.rs` (panel order), `crates/pe-engine/src/doc.rs` (`same_levels_input`, `same_curves_input`), `crates/pe-app/src/app/` (window tests).

- **Where:** after Film Setup, before Colour Balance (design 11.1), for raw negatives only. Open to start with on a raw negative.
- **What it holds,** top to bottom: the film base swatch with its eyedropper (Task 11) and *Detect* (the base from the border again); **Auto** (Auto again, one undo step "auto conversion"; for special film it aligns: Auto pressed is the user's choice, design 7); *Exposure* (−3.0 … +3.0 stops, step 0.05); *Contrast* (−100 … 100, step 1); *Shadows* and *Highlights* rows of Red / Green / Blue balance sliders (−100 … 100, colour only); the *Black* and *White* eyedroppers (Task 11); *Trim…* (Task 12). Every number can be typed. The shared panel frame (`tool_panel.rs`): fold, on/off, Reset.
- **Off** shows the raw negative (call C11). **Reset** gives `neutral(base)` and leaves the base (call C11). Temperature and tint are the Colour Balance panel's, right after (call C1); there is no second pair here.
- **Drags** are one undo step, through stage 2's drag tokens. Typing a number is one step.
- **The histogram:** `same_levels_input` and `same_curves_input` also compare `film`, `conversion` and `geometry.trim` (a change to any of them changes what goes into Levels).

- [ ] **Step 1: Failing tests** (window tests on `curve_keys::Window`, as stage 2's panels):
  - `the_panel_is_there_for_raw_negatives_only`; `it_comes_after_film_setup`.
  - `a_conversion_drag_is_one_undo_step`; `typing_a_number_is_one_step`.
  - `off_shows_the_negative_and_on_brings_it_back`; `reset_keeps_the_base`.
  - `auto_again_is_one_undo_step`.
  - `a_conversion_change_redraws_the_histogram`; `a_trim_change_redraws_the_histogram`.
  - `balance_rows_are_hidden_for_a_grey_scan`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): the Negative Conversion panel`. **Step 5:** One Opus check; fixes; push. **Step 6:** Ste's Mac hand check (Billy writes the steps); PC step.

---

### Task 11: The conversion eyedroppers

**Files:** `crates/pe-app/src/tools.rs`, `crates/pe-app/src/worker.rs` (`Job::Sample` answers with `DevelopTrace`), `crates/pe-engine/src/render.rs` (`sample`), `crates/pe-app/tests/image_tools.rs`.

Three, in the panel (call C7):
- **Film base:** click the film border. The base becomes the sample's scanner values (`DevelopTrace.conversion.scanner`, averaged in linear light over the 5 × 5 square, as stage 2's samples). Refused, changing nothing, when the sample is darker than the picture's own 50th percentile in any channel (it is not film border; the message says so).
- **Black:** click what should be black. Each channel's black point is set so that the sample's `t` is 0 in every channel (its density becomes `lo` in each), the balance unchanged; the white points kept, `make_valid` keeping the span.
- **White:** the same for white, `t = 1`.
Grey is left to Levels' grey eyedropper and Colour Balance (call C7).

The trace is in f64 through the reference (Task 4), so an averaged sample between steps is exact. Samples carry the tool use and a sequence number (stage 2's rules): a sample after Esc, another tool, a switch or a version change makes no edit; an ordinary click whose sample comes after the release still completes once (S2-M3-R1).

- [ ] **Step 1: Failing tests.** `conversion_eyedroppers_at_the_extremes_stay_valid` (a black pixel, a pixel brighter than the base, a pixel equal to the base, the holder's opaque edge, a grey scan); `the_black_eyedropper_makes_the_sample_black`, `the_white_eyedropper_makes_the_sample_white` (through `trace`, each channel within 1e-6 of 0 or 1); `the_base_eyedropper_refuses_the_picture`; `a_base_sample_after_a_switch_makes_no_edit`; `a_base_eyedropper_click_completes_after_release`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): film base, black and white eyedroppers`. **Step 5:** One Opus check; fixes; push.

---

### Task 12: The trim on the image

**Files:** `crates/pe-app/src/trim_tool.rs` (new), `crates/pe-app/src/view/viewer.rs` (draw untrimmed while the tool is in use; the overlay), `crates/pe-app/src/tools.rs`, `crates/pe-app/src/shortcuts.rs`.

- *Trim…* (in the panel; for raw positives, in Film Setup) starts the tool: the viewer shows the **whole** scan (the document drawn with `trim: None`, the trim held by the tool), the parts outside the trim dimmed, the trim's edges and corners as handles.
- Dragging an edge or a corner moves it (whole level 0 pixels, at least 64 each way, inside the scan). *Detect* puts Auto's border back; *No trim* takes it off.
- **Enter** or *Done* commits the trim: one undo step "trim". **Esc** leaves the trim as it was. Another tool, a switch, a version change or closing the panel is Esc. Turned photos: the handles work in what is seen; the trim is stored unturned.
- Arrow keys while the tool is in use do not step the strip (stage 2, B3).

- [ ] **Step 1: Failing tests.** `the_whole_scan_shows_while_trimming`; `enter_commits_one_step`; `esc_changes_nothing`; `a_switch_while_trimming_changes_nothing`; `handles_work_on_a_turned_photo`; `the_trim_stays_inside_the_scan_and_at_least_64`; `arrows_while_trimming_do_not_change_photo`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): the trim on the image`. **Step 5:** One Opus check; fixes; push; Ste's hand check.

---

### Task 13: Film stocks: conversion presets, the roll, Copy from previous

**Files:** `crates/pe-app/src/settings_presets.rs`, `crates/pe-app/src/session/presets.rs`, `crates/pe-app/src/panels/settings_menu.rs`, `crates/pe-app/tests/settings.rs`.

- `Group::Conversion` ("Negative conversion"), offered only on raw negatives. It holds the **whole conversion, base included, never the trim** (call C13). This is the design's "film stock" (design 7, call 7): no film-stock list ships with the app.
- `PRESET_FORMAT = 2`. A format 1 preset still loads. A format 2 preset is refused by the stage 2 build as too new (seen, as for the edits file).
- Applying a preset with the conversion group, or Copy from previous photo with it, sets the folder's remembered conversion (Task 8) and clears `BaseEstimated`.
- Copy from previous photo includes the conversion group when both photos are raw negatives (design 5.4: "the one-conversion-per-roll case").

- [ ] **Step 1: Failing tests.** `a_film_stock_preset_keeps_the_base_not_the_trim`; `the_conversion_group_is_offered_only_on_raw_negatives`; `copy_from_previous_carries_the_conversion`; `a_format_2_preset_is_refused_by_the_stage_2_reader`; `bad_preset_files_are_refused` extended (a conversion group with `NaN`, base 0, black above white); `applying_a_film_stock_sets_the_roll`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): film stocks (conversion presets) and the roll's conversion`. **Step 5:** One Opus check; fixes; push.

---

### Task 14: Before and after, shortcuts, the top bar

**Files:** `crates/pe-app/src/before_after.rs`, `crates/pe-app/src/shortcuts.rs`, `crates/pe-app/src/app/top_bar.rs`.

- **Before** (stage 2's call C1, held `\` and the split view) keeps the conversion and the trim: Before is every tone tool off, as now. The conversion's own off switch shows the negative (call C12).
- **Shortcuts** (design 11.3; the full table is the stage plan's): none of Photoshop's apply to a negative conversion. New: `Cmd/Ctrl+Shift+N` opens and scrolls to Negative Conversion (the fold-on-second-press rule of decision 163). The trim tool has no key until stage 7's crop (`C`).
- **Top bar:** the new notices fit the one-row bar (decision 161); `top_bar_layout` tests extended with `BaseEstimated` and a three-tick `ColourKeptAsShot`.

- [ ] **Step 1: Failing tests.** `before_keeps_the_conversion`; `cmd_shift_n_opens_negative_conversion`; `the_new_notices_fit_one_row`. **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; gates. Commit: `feat(app): before/after, shortcut and notices for the conversion`.

---

### Task 15: Black-and-white raw negatives

**Files:** `crates/pe-engine/tests/convert.rs`, `crates/pe-engine/tests/samples.rs`, `crates/pe-app/tests/opening_raw.rs`.

The maths, cache, develop, Auto and panel already work on one channel (Tasks 4 to 13 test the grey case alongside). This task checks it end to end and with Ste's scan.

- [ ] **Step 1: Failing tests.** `a_bw_raw_negative_is_one_channel_everywhere` (a generated grey negative: one channel in the cache, the conversion, the tone stage until toning, the export written grey when chosen, the preview); `a_bw_raw_negative_toned_becomes_rgb` (stage 2's rule A2).
- [ ] **Step 2:** FAIL or PASS (record which; anything failing is fixed). **Step 3: Waits for Ste's B&W 16-bit HDR RAW:** `samples/120-bw` or `35mm-bw`; the sample check classifies it, opens it converted, exports it; Ste looks at it on both machines.

---

### Task 16: The benchmark

**Files:** `spikes/silverfast-benchmark/` (new; not a workspace member, as `spikes/photoshop-curves`).

**Waits for Ste's pair:** one frame scanned as an 8-bit SilverFast positive and as a 64 Bit HDRi RAW (design 7).

- [ ] **Step 1:** The spike: `compare <silverfast.tif> <export.tif> <out dir>`: lines the two up (the SilverFast positive is cropped and may be a different size: best match of scale and offset on a reduced copy, reported), then for the overlap: mean and 95th-percentile colour difference (CIE ΔE 2000, through Little CMS to Lab, D50), the mean per channel, and a picture of where they differ. Kept so the numbers can be repeated.
- [ ] **Step 2:** On both machines: Auto alone, export as 16-bit TIFF in Adobe RGB, compare. Record in the results file.
- [ ] **Step 3:** **Ste's judgement**, side by side, both machines: "visibly close from Auto alone". Then Ste adjusts by hand (the panel, then stage 2's tools) until it matches or beats SilverFast in his eye. If Auto alone is not close, the calls behind it (C3 range, C4 percentiles) are tuned on this frame with Ste watching, each change recorded with the numbers before and after.
- [ ] **Step 4:** The cross-processed scan (when supplied): Auto stays off on open (the tick), the conversion keeps its colour; Ste looks. A souped RAW (if supplied): the same.

---

### Task 17: Checks and stage acceptance

- [ ] **Step 1:** Mac: the four gates; `cargo test --release -p pe-engine --test golden --test samples` with samples. The five existing golden files unchanged (`git diff --exit-code`); two new golden files, `conversion_colour.tif` and `conversion_bw.tif` (a generated negative with a set conversion, trim and a little tone), written once with `PE_REGEN_GOLDEN`, within `golden.rs`'s ±2/65535 on both machines. Record in the results file.
- [ ] **Step 2:** PC: the same, the two new golden files within the same tolerance of the Mac's.
- [ ] **Step 3:** Speed on the laptop, with `--debug`, every number against its target: open a 120 HDRi RAW to its first sharp converted view (< 6 s, Auto included); a conversion slider drag at fit view (≥ 15, Mac ≥ 30); every stage 2 measure still met (tone drag, open of an 8-bit 35 mm scan, pan and zoom, export of a 120 frame, peak memory with a 120 HDRi RAW < 2.5 GB).
- [ ] **Step 4:** The Google Drive round trip once with a converted raw negative (the conversion and trim arrive; the edits files stay hidden).
- [ ] **Step 5:** Ste's acceptance (design 15, row 3): the benchmark passes in his judgement (Task 16). Then Ste says whether he switches to RAW scanning.
- [ ] **Step 6:** The Mac and PC stage reviews, then the independent review of stage 3. Ste then decides on stage 3; merge into `main` on his say-so.

---

## Calls for Ste

Choices the design leaves open, made here so building can start. Each can be changed before or during the build. The PLAIN version explains each.

| # | Call | Where |
|---|---|---|
| C1 | Temperature and tint are the Colour Balance panel's, which comes right after Negative Conversion. The conversion has no second pair. | Task 10 |
| C2 | The converted positive is taken as linear Adobe RGB colours, as raw slides already are (design 6.3), then goes into the working space. | Task 4 |
| C3 | The print curve: a straight line in log exposure with a soft toe into black, 2.0 decades from black to white at contrast 0; contrast +50 doubles it, −50 halves it. Tuned on the benchmark frame by eye. | Tasks 4, 16 |
| C4 | Auto's black and white points: each channel's 0.1 % and 99.9 % points of density inside the trim, less a 2 % margin. Tuned on the benchmark frame. | Tasks 7, 16 |
| C5 | The trim: set by Auto on raw negatives; settable by hand on raw negatives and raw slides; never on developed scans (cropping those is stage 7). | Tasks 6, 12 |
| C6 | Souped, redscaled or cross-processed film: the film base is still removed, but nothing else is automatic. It starts from the last conversion you set on that folder (the roll), or else from plain defaults. | Tasks 7, 8 |
| C7 | Three eyedroppers in the conversion: film base, black and white. Grey is left to Levels and Colour Balance. | Task 11 |
| C8 | No film border found (your raw sample has almost none): the base is taken from the folder's last base (the roll), or else estimated from the clearest part of the frame, and a notice asks you to pick it with the eyedropper. | Tasks 7, 8 |
| C9 | While Auto works (well under a second), the photo shows "Working out the conversion…", not the orange negative. | Task 8 |
| C10 | Auto's result is the photo's starting point: Undo doesn't go back to the negative. If you changed something before it arrived, it comes as one undo step. | Task 8 |
| C11 | Auto sets the base and the black and white points only; exposure, contrast and the balances go back to 0. *Reset* gives plain defaults and keeps the base. The panel's off switch shows the raw negative. | Tasks 7, 10 |
| C12 | Before/after (holding `\`) keeps the conversion, so "before" is the converted photo with no tone tools, not an orange negative. | Task 14 |
| C13 | A film stock is a saved setting holding the whole conversion, film base included, but never the trim (each frame has its own). | Task 13 |
| C14 | In the thumbnail strip, a raw negative not yet opened shows as the negative; once opened, it shows converted. | Task 8 |
| C15 | Exposure −3 to +3 stops; contrast −100 to +100; the shadow and highlight balance −100 to +100 per colour. | Tasks 2, 10 |

## Open items from stage 2

| Item | In this plan? |
|---|---|
| The outside reviewer's Mac speed letter (Instruments, block sizes, reuse balance and encode while Levels is dragged) | Yes, Task 1 |
| Redscale and Cross-processed ticks (design amended 27 November, not built) | Yes, Tasks 2, 3 |
| Started with a bare file name (`pe-app "x.tif"`), the strip never appears (the folder is taken as the empty path) | Yes, with Task 8: the start-up path is made absolute (`std::path::absolute`) before anything uses it; test `a_relative_start_path_still_lists_the_folder` |
| Decision 103's Levels comparison files are not in the repository | No: Curves' are (`spikes/photoshop-curves`); stays open |
| `stage-2-faster-powers` (decision 196, taken out for S2-FIN1) | No: kept for a later stage; its approximation failed near a black point |
| Ste's stage 3 scans: the benchmark pair, a B&W 16-bit HDR RAW, a souped RAW, a cross-processed scan | Tasks 15, 16 wait for them; everything before Task 15 runs on generated negatives and the one raw sample |

## Coverage of the design

| Design | Where |
|---|---|
| 4.2 [B] 3b raw negative: negative conversion → working space | Tasks 4, 5 |
| 4.2 [C] 4 geometry: trim border | Tasks 6, 12 |
| 4.3 a cache after [B] that survives tone edits | Task 5: raw negatives cache before [B]; the conversion is per row and cheap (a table look-up), so it needs no cache of its own and a conversion drag never touches the cache |
| 4.5 the edit document holds conversion parameters; a slider drag is one undo step | Tasks 2, 10 |
| 5.4 presets: the negative conversion group; Copy from previous photo | Task 13 |
| 6.2 Souped, Redscale, Cross-processed ticks; any of them: no Auto on open, a notice | Tasks 2, 3, 8 |
| 6.3 raw negative: the conversion defines the result; raw scans export Adobe RGB / Gray Gamma 2.2 by default | Tasks 4, 5 (the export default is stage 1's, unchanged) |
| 7 method 1, film base: auto from the edges, eyedropper, preset | Tasks 7, 11, 13 |
| 7 method 2, density per channel | Task 4 |
| 7 method 3, per-channel black and white in density: Auto (percentiles inside the trim, border ignored), eyedroppers, by hand | Tasks 4, 7, 10, 11 |
| 7 method 4, invert and a print-like curve with exposure and contrast | Task 4 |
| 7 method 5, to the working space; everything after is stage 2's pipeline | Tasks 4, 5 |
| 7 controls: film base, Auto, exposure, contrast, per-channel shadow and highlight balance, temperature/tint | Task 10 (temperature/tint: call C1) |
| 7 nothing corrects itself continuously; Auto once on first open; special film no Auto | Global Constraints; Task 8 |
| 7 film stocks: no database; a saved conversion preset | Task 13 |
| 7 B&W on one channel | Tasks 4, 15 |
| 7 film-border trim: auto-detected, adjustable, the default crop, kept out of Auto | Tasks 6, 7, 12 |
| 7 benchmark; cross-processed check | Task 16 |
| 11.1 Negative Conversion panel after Film Setup, raw negatives only | Task 10 |
| 11.3 shortcuts | Task 14 |
| 12.1 unit tests, golden renders, sample checks, both machines, Ste's eye | Every task; Task 17 |
| 13 open a 120 HDRi RAW < 6 s; slider drag ≥ 15 (30 Mac); the rest kept | Tasks 9, 17 |
| 15 row 3 "done when": benchmark passes; Ste switches to RAW | Tasks 16, 17 |
