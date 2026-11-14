# Stage 2: Tone and Colour Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ste can take an 8-bit scan from open to an exported final with tone and colour he is happy with, without Photoshop: histogram, Levels (first and best), Curves, colour balance, saturation and vibrance, black-and-white conversion and toning, saved settings, and before/after, on the Mac and the Windows laptop.

**Architecture:** A tone stage in `pe-engine` runs after the cached working tiles and before the output transform, in the fixed order of design 4.2 [C]. The per-channel steps (colour balance, Levels, Curves) are compiled into one table per channel; the cross-channel steps (saturation and vibrance, black-and-white mix, toning) run per pixel after it. Tone-shaped tools present and compute in a perceptual encoding of the working space (the sRGB tone curve on the working primaries); storage stays linear. One `ToneStage` serves the screen, export and the stored preview, so they cannot drift apart. A document with no tone set skips the stage entirely, so every stage 1 output stays byte for byte the same. `pe-app` adds the right-hand tool panels, the histogram, eyedroppers, on-image curve adjustment, before/after and saved settings.

**Tech Stack:** As stage 1 (Rust 2024, egui/eframe 0.37 on wgpu, lcms2, serde, rayon). No new crate is expected; anything new goes through `cargo add`, a licence check, and Ste's OK if it is outside the allow-list.

**Branch:** `stage-2-tone-colour`, from `main` at `1266056` (stage 1, accepted 14 November 2026).

**Reviews:** none yet. The in-house and independent reviews of this plan are recorded here as they happen, as in the stage 1 plan.

**Spec:** `docs/superpowers/specs/2026-11-11-photo-editor-design.md`, sections 4.2, 4.3, 4.5, 5.4, 8, 11, 12.1, 13 (the tone slider row) and 15 (row 2). The stage 1 sign-off conditions: `docs/Reviews/PhotoEditor-stage-1-final-signoff-verification.md`, Moderate Improvements.

## Global Constraints

Carried from stage 1, unchanged:

- The original scan is never opened for writing, never overwritten, never offered as an export target.
- `pe-io`, `pe-color`, `pe-engine` and `pe-sidecar` do not depend on `pe-app`, `egui`, `wgpu` or any windowing crate.
- No full-image `f32` buffer exists at any time. Float data exists per tile or per row band only.
- Permissive licences only (the stage 1 allow-list). Add crates with `cargo add`; commit `Cargo.lock`.
- Every public type derives `Debug`. Error enums derive `Debug, thiserror::Error`. Files under `tests/` begin with `#![allow(clippy::unwrap_used)]`.
- Colour: working space linear ProPhoto (ROMM), D50, `f32`, unbounded until quantisation. Conversions relative colorimetric with black-point compensation. All 8-bit output dithered as in stage 1.
- Greyscale scans stay single-channel through the engine. **New in stage 2:** they become three-channel at toning (design 4.2), as well as at display and JPEG output.
- The UI thread does no pixel work and no file I/O. **The one stage 1 exception stays and is named:** the export window's `dest.exists()` check (`export/window.rs`). Task 1 moves it, and the new stamp read, to the worker.
- User-facing errors are plain sentences saying what happened and what to do. No panic reaches the user from a bad file, a bad preset or a bad edits file.
- Sizes and counts read from a file are untrusted. Every list read from an edits file or a preset file is bounded while it is read (the IH-14 rule: `bounded` in `pe-sidecar/src/format.rs`), not after.
- Temporary files belong to the operation that made them. **Export deletes nothing by name except its own temporary file** (decision 36). No task in this plan adds a delete-by-name to export.
- None of Ste's photographs are committed. CI uses generated fixtures. Tests needing `samples/` skip when it is absent.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo deny check licenses` pass before every commit.
- CI runs only when asked, and only on Windows (handover, Open items). The Mac runs the four gates before every commit; the PC runs them at each milestone.
- Pushing needs Ste's go-ahead. Merging into `main` needs Ste's say-so after he accepts the stage.

New for stage 2:

- **Tone values are always valid.** Every tone value is clamped to its range by the panel before it enters the document, and checked by `Tone::validate` when an edits file or a preset is read. A value that is not finite, or out of range, makes the file corrupt (edits file) or unusable (preset). A curve has at most `MAX_CURVE_POINTS` (64) points.
- **Identity is free.** A document whose tone is identity (Task 7) renders, exports and previews byte for byte as stage 1 did. The stage 1 golden files are the guard and are never regenerated in this stage.
- **One pipeline.** The screen, export, the stored preview, the histogram and eyedropper samples all use the same `ToneStage`.
- **Edits files are format 3.** An older build refuses a format 3 file (it is too new), rather than opening it and dropping its tone on the next save. Every format 1 and 2 file opens and saves as format 3.
- Performance targets (design 13), on the Windows laptop: everything stage 1 met stays met, and a **tone slider drag at fit view draws at least 15 updates a second (30 on the Mac)**. A missed target is reported with the measured number, not relaxed.

## Review Focus

Inputs the design implies but its own examples do not exercise, most likely first. Each is pinned by a named test.

1. **An edits file from elsewhere with an absurd tone section**: a curve with 10,000 points, `NaN` gamma, `in_black` above `in_white`, strength 1e30. Refused while it is read, as a corrupt file, with no large allocation. → Task 3 `long_curve_lists_are_refused_while_read`, `tone_values_out_of_range_make_the_file_corrupt`.
2. **Ste's existing format 2 edits files**: open with default tone and save as format 3, nothing else changed. → Task 3 `a_format_2_file_written_by_the_stage_1_code_opens_and_saves_as_format_3`.
3. **A stage 1 build opening a stage 2 edits file**: refused as too new, the file left alone. → Task 3 `format_3_is_too_new_for_format_2_code` (a unit test on the version check, since the old build can't run in the test).
4. **Default tone changes nothing**: all three stage 1 golden renders, and the sample checks, pass unchanged. → Task 8 `identity_tone_leaves_every_stage_1_output_alone`; the existing `golden.rs`.
5. **Preview and export disagree**: the same pixel with tone set comes out the same through a display tile and through export. → Task 8 `screen_and_export_agree_with_tone_set`.
6. **A toned greyscale scan**: drawn in colour, exported as RGB (TIFF and JPEG), previewed in colour in the strip. → Task 8 `toned_grey_scan_becomes_rgb_everywhere`.
7. **Settings made on a colour photo applied to a greyscale one** (and the reverse): colour-only groups are ignored on grey, nothing errors. → Task 18 `colour_settings_on_a_grey_photo_apply_what_fits`.
8. **Undo pressed, or the photo switched, in the middle of a slider drag**: the drag ends; one undo step for the drag; no edit lands on the wrong photo. → Task 11 `undo_mid_drag_ends_the_drag_first`, `switching_photo_mid_drag_ends_the_drag`.
9. **A small scan whose fit level is level 0**, and a one-pixel-wide scan: the histogram and samples work. → Task 10 `histogram_of_a_tiny_scan`.
10. **Levels with input black equal to input white**, gamma at its limits, output black above output white (an inversion, which Photoshop allows). → Task 5 `levels_edges`.
11. **The clipping overlay when nothing clips**, and when everything does. → Task 12 `clipping_overlay_marks_only_clipped_pixels`.
12. **A preset file that is not one** (empty, 10 MB, wrong JSON, unknown group names): listed as unusable, never applied, never a crash. → Task 18 `bad_preset_files_are_refused`.

## First milestone: Levels from end to end

Design 8 says Levels is built first and gets the most attention. Tasks 1 to 12 deliver it end to end, on both machines, before Curves starts:

- the stage 1 conditions are closed (Tasks 1 and 2);
- the tone stage exists in the engine, with every step's maths, and stage 1's outputs are unchanged (Tasks 3 to 8);
- redraw speed is measured, and made fast enough, **before** any panel is built, so the panels are built on their final timing (Task 9);
- the histogram, drag-as-one-undo-step, the Levels panel, eyedroppers and the clipping overlay work in the app (Tasks 10 to 12).

**Milestone check (end of Task 12):** on both machines, Ste opens an 8-bit scan, uses Levels with the histogram, drags the sliders, uses the eyedroppers and the clipping overlay, undoes a drag in one step, exports, and reopens. Billy reads the redraw rate with `--debug`. Ste applies the same Levels numbers in Photoshop and in the app to the same scan, and compares (call C6). Problems found here are fixed before Task 13.

## File Structure

```
crates/pe-engine/src/
  tone/
    mod.rs          Tone (the settings), validate, is_identity, output_channels
    encode.rs       the perceptual encoding and its fast tables
    balance.rs      temperature and tint as channel gains
    levels.rs       one Levels channel as a function
    curve.rs        a curve: natural cubic spline through its points
    colour.rs       saturation and vibrance, black-and-white mix, toning
    stage.rs        ToneStage: settings compiled for one scan; apply, trace; the slow reference
  histogram.rs      Histogram, and Renderer::histogram
  render.rs         (modified) tone in display tiles, export rows and the preview; samples; clipping overlay
  export.rs         (modified) tone in written rows; output channels and profile after tone; S2-F1..F3
  install.rs        (modified) S2-F2's reported leftover
  doc.rs            (modified) EditDoc.tone; Eq dropped
crates/pe-sidecar/src/format.rs   (modified) format 3, migration, tone validation, bounded curve lists
crates/pe-sidecar/tests/data/format2_stage1.pedit   (new) written by the stage 1 code
crates/pe-app/src/
  panels/
    tool_panel.rs   the shared frame: collapsible, on/off, reset
    histogram.rs    the histogram widget and clipping toggle
    levels.rs       the Levels panel
    curves.rs       the curve editor
    balance.rs      colour balance
    saturation.rs   saturation and vibrance
    bw_toning.rs    black-and-white and toning
  settings_presets.rs   saved settings: groups, files, apply, copy from previous photo
  tools.rs          the active image tool (eyedroppers, curve point on the image) and its events
  before_after.rs   hold-to-compare and the split view
  worker.rs         (modified) histogram and sample jobs; failed tiles not retried; display profile diagnostic
  session.rs, photo_state.rs   (modified) drag coalescing; settings actions; previous photo's tone
  view/viewer.rs, view/transform.rs   (modified) screen-to-image points; overlay; split view
  app.rs, shortcuts.rs, debug.rs   (modified) right-hand panel order; shortcuts; edits drawn per second
  export/window.rs  (modified) S2-F1 confirmation stamp, read on the worker
crates/pe-engine/tests/
  tone.rs           engine tone tests
  golden/           two new tone golden files
docs/superpowers/plans/2026-11-14-stage-2-handover.md (+ -PLAIN.md)   started in Task 1
```

The stage 1 handover is kept until Ste says it can go.

---

### Task 1: Carried conditions in export (S2-F1, S2-F2, S2-F3)

The stage 1 sign-off's conditions for export, each with the reviewer's completion check as a named test.

**Files:**
- Modify: `crates/pe-engine/src/{export.rs,install.rs,error.rs}`, `crates/pe-app/src/{session.rs,worker.rs,export/window.rs}`
- Test: `crates/pe-engine/tests/export.rs`, `crates/pe-app/tests/exporting.rs`
- Create: `docs/superpowers/plans/2026-11-14-stage-2-handover.md` and `-PLAIN.md`

**Interfaces:**
```rust
// pe-engine
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination {
    /// Nothing was at the name when the user confirmed.
    Absent,
    /// The user confirmed replacing this file.
    Confirmed(SourceStamp),
}
pub fn export(.., dest: &Path, expected: Destination, ..) -> Result<(), EngineError>; // new argument; export_hooked too
pub enum EngineError { ..,
    /// The file at the export's name is not the one the user confirmed (S2-F1).
    ConfirmAgain(PathBuf),
    /// A copy onto a disk that can't move safely stopped part-way (S2-F2).
    LeftIncomplete(PathBuf),
    /// No free `.replaced` name is left (S2-F3).
    TooManyKept(PathBuf),
}
// pe-app
pub struct ExportRequest { .., pub expected: Destination }
pub enum Job { .., CheckDestination { path: PathBuf, token: u64 } }
pub enum Done { .., DestinationChecked { token: u64, result: Destination } }
```
- **S2-F1.** The export window asks the worker what is at the chosen name (`CheckDestination`), instead of calling `dest.exists()` on the UI thread. `Absent` exports at once. `Confirmed(stamp)` shows the Replace question, and the request carries that stamp. In the engine, `refuse_the_scan`'s start check compares: if the request says `Absent` and something is there, or it says `Confirmed(s)` and the file there is not `s` (`is_same_file`), the result is `ConfirmAgain`, before anything is written. The commit-time check keeps using the stamp read at start, as now. The app answers `ConfirmAgain` by asking the Replace question again for the file now there.
- **S2-F2.** `copy_into_new` reports, on failure, whether it had made its file (`create_new` succeeded). `TempFile::commit` maps that to `LeftIncomplete(dest)`: "Couldn't finish saving {name}: an empty file was left with that name. Delete it, or export under a new name." Cleanup stays through the handle; nothing is deleted by name.
- **S2-F3.** `set_aside` returns `TooManyKept(dest)` when `.replaced` to `.replaced.1000` are all taken: "There are already 1,000 kept copies of {name} (files ending .replaced). Delete some, or export under a new name." No existing `.replaced` file is ever overwritten.

- [ ] **Step 1:** Write the failing tests:
  - `confirmed_replace_refuses_a_file_changed_while_waiting` (the reviewer's check): confirm Replace on `old.tif`; before the job starts, replace it with a different file; export returns `ConfirmAgain`; both files intact; no leftovers.
  - `absent_destination_refuses_a_file_that_appeared`: `Absent`, then a file appears before the job starts → `ConfirmAgain`, the file intact.
  - `a_failed_copy_names_what_it_left` (the reviewer's check, `#[cfg(unix)]`): `copy_into_new` from a directory (reading fails after the new file is made) → the error says the file was made; through `put_in_place`, `LeftIncomplete`. The by-hand `a_failed_copy_leaves_its_own_file_empty` is extended to assert the message.
  - `kept_copies_are_never_overwritten_and_running_out_says_so` (the reviewer's check): with `.replaced` and `.replaced.2` to `.replaced.1000` present, Replace → `TooManyKept`; every existing file unchanged.
  - In `pe-app`: `export_window_checks_the_destination_on_the_worker`; `confirm_again_asks_the_replace_question_again`.
- [ ] **Step 2:** Run `cargo test -p pe-engine --test export` and `cargo test -p pe-app --test exporting` → FAIL.
- [ ] **Step 3:** Implement. Start the stage 2 handover (what to run on the PC, decisions, open items), with its PLAIN companion.
- [ ] **Step 4:** Run → PASS; the four gates. Commit: `fix(export): S2-F1 to S2-F3, the stage 1 sign-off conditions`.

---

### Task 2: Display diagnostic and failing tiles (R6-M1's remainder)

**Files:**
- Modify: `crates/pe-app/src/{display_profile.rs,worker.rs,notices.rs,session.rs}`
- Test: inline tests in `worker.rs` and `display_profile.rs`

**Interfaces:**
```rust
pub fn read_display_profile(source: ProfileSource) -> DisplayProfileRead;
pub struct DisplayProfileRead { pub profile: IccProfile, pub fell_back: Option<FallbackReason> }  // None: a usable profile, or none reported
pub enum FallbackReason { Unreadable, CantDrawTiles }
// worker: a tile that failed is not asked for again in the same generation
pub struct TileFailure { pub generation: u64, pub id: TileId, pub message: String }
pub fn tile_failures(&self) -> Vec<TileFailure>;   // the current generation's
```
- A fallback for `Unreadable` or `CantDrawTiles` shows the badge "Your screen's colour profile can't be used. Showing colours as standard sRGB." The badge goes away when a usable profile is read. A system with no profile shows nothing, as now.
- The worker records a failed tile with its generation. `want_tiles` does not start it again in that generation. A new generation (any edit, a profile change, a new photo) tries it again. While any tile of the current generation has failed, the top bar shows "Part of the picture couldn't be drawn: {message}".

- [ ] **Step 1:** Write tests: `an_unusable_screen_profile_says_so` and `no_reported_profile_says_nothing` (display_profile.rs); in worker.rs, with a test hook that makes one tile id fail, `a_failing_tile_is_not_retried_in_its_generation`, `a_new_generation_tries_it_again` (the reviewer's check: a bounded number of attempts, a visible diagnostic, success after a change) and `the_failure_is_reported`.
- [ ] **Step 2:** Run `cargo test -p pe-app --lib` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS; gates. Commit: `fix(app): screen-profile fallback is shown; failed tiles are not retried until something changes`.

---

### Task 3: Tone settings in the edit document; edits files format 3

**Files:**
- Create: `crates/pe-engine/src/tone/mod.rs`
- Modify: `crates/pe-engine/src/{doc.rs,lib.rs}`, `crates/pe-sidecar/src/format.rs`
- Create: `crates/pe-sidecar/tests/data/format2_stage1.pedit`
- Test: `crates/pe-engine/tests/tone.rs`, `crates/pe-sidecar/tests/sidecar.rs`, `crates/pe-sidecar/tests/list_limits.rs`

**Interfaces:**
```rust
// Field names are part of the file format.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)] #[serde(default)]
pub struct Tone {
    pub balance: Balance, pub levels: Levels, pub curves: Curves,
    pub saturation: Saturation, pub bw: BwMix, pub toning: Toning,
}
#[serde(default)] pub struct Balance { pub on: bool, pub temperature: f32, pub tint: f32 }      // on: true; -100..=100, 0
#[serde(default)] pub struct Levels { pub on: bool, pub master: LevelsChannel, pub red: LevelsChannel, pub green: LevelsChannel, pub blue: LevelsChannel }
#[serde(default)] pub struct LevelsChannel {
    pub in_black: f32, pub in_white: f32,   // perceptual 0..=1, in_black + 2/255 <= in_white; default 0, 1
    pub gamma: f32,                          // 0.10..=9.99, default 1
    pub out_black: f32, pub out_white: f32,  // 0..=1 each, either order; default 0, 1
}
#[serde(default)] pub struct Curves { pub on: bool, pub master: Curve, pub red: Curve, pub green: Curve, pub blue: Curve }
pub struct Curve { pub points: Vec<[f32; 2]> }   // perceptual; default [[0,0],[1,1]]
pub const MAX_CURVE_POINTS: usize = 64;
#[serde(default)] pub struct Saturation { pub on: bool, pub saturation: f32, pub vibrance: f32 }  // -100..=100, 0
#[serde(default)] pub struct BwMix { pub on: bool, pub red: f32, pub green: f32, pub blue: f32 }  // on: false; -200..=300 each; default 29, 71, 0 (call C4)
#[serde(default)] pub struct Toning { pub on: bool, pub highlights: Tint, pub shadows: Tint, pub split: bool, pub balance: f32 }  // on: false; balance -100..=100
#[serde(default)] pub struct Tint { pub hue: f32, pub strength: f32 }   // 0..360, 0..=100
impl Tone { pub fn validate(&self) -> Result<(), ToneError>; }
impl Curve { pub fn identity() -> Self; pub fn is_identity(&self) -> bool; }
pub struct EditDoc { pub film: FilmSetup, pub input_profile: InputProfileChoice, pub geometry: Geometry, pub tone: Tone }
```
- `EditDoc`, `FilmSetup` and their parts drop `Eq` (floats). Nothing needs it: `History` and `PhotoState::edit` use `PartialEq`. Confirm with `cargo check` after the change.
- `Curve` deserialises through the bounded list reader (`MAX_CURVE_POINTS`); `points` must be 2..=64, `x` strictly increasing by at least 1/255, every value finite and within 0..=1.
- `Tone::validate` checks every range above and that every number is finite. `Sidecar::validate` calls it for every version: a failure is `Corrupt`.
- `FORMAT_VERSION` becomes 3. Migration 2 → 3 adds nothing: format 2 has no tone, and `#[serde(default)]` gives identity. Format 1 migrates through 2 as now.

- [ ] **Step 1:** Make the fixture: in a temporary worktree at `1266056` (the stage 1 merge), write a format 2 edits file with two versions, a turn and a custom input profile, using the stage 1 code (the recipe used for `format1_custom_profile.pedit`). Copy it to `tests/data/format2_stage1.pedit`; remove the worktree.
- [ ] **Step 2:** Write tests:
  - `tone.rs`: `default_tone_is_valid_and_identity`; `tone_serde_roundtrip`; `tone_values_out_of_range_are_invalid` (one case per range, plus `NaN` and infinity for each float).
  - `sidecar.rs`: `a_format_2_file_written_by_the_stage_1_code_opens_and_saves_as_format_3` (versions, turns and profile unchanged; tone default; saved file says 3); `format_3_is_too_new_for_format_2_code` (a file claiming format 4 is `TooNew`; the version constant is 3); `tone_values_out_of_range_make_the_file_corrupt`.
  - `list_limits.rs`: `long_curve_lists_are_refused_while_read` (100,000 points; largest allocation bounded as for the other lists).
- [ ] **Step 3:** Run `cargo test -p pe-engine --test tone`, `cargo test -p pe-sidecar` → FAIL.
- [ ] **Step 4:** Implement. **Step 5:** Run → PASS; gates. Commit: `feat(engine): tone settings in the edit document; edits files are format 3`.

---

### Task 4: The perceptual encoding

**Files:**
- Create: `crates/pe-engine/src/tone/encode.rs`
- Test: inline

**Interfaces:**
```rust
/// The sRGB tone curve, applied to working-space (linear ProPhoto) values.
/// Extended beyond 0..=1: odd-symmetric below 0, the same power law above 1.
pub fn encode(linear: f32) -> f32;
pub fn decode(perceptual: f32) -> f32;
/// Tables for the hot path: `encode` over linear 0..=1 (65,537 entries) and
/// `decode` over perceptual 0..=1 (4,097 entries), linearly interpolated.
/// Outside 0..=1 they call the exact functions.
pub struct Encoding { .. }
impl Encoding { pub fn get() -> &'static Encoding; pub fn encode(&self, x: f32) -> f32; pub fn decode(&self, v: f32) -> f32; }
```
- [ ] **Step 1:** Write tests: `encode_matches_srgb_at_known_points` (0, 0.0031308, 0.18, 0.5, 1 against their published values); `decode_inverts_encode` (a sweep of 100,000 points over -0.5..=2, round trip within 1e-6 relative); `tables_match_the_functions` (1,000,000 points over 0..=1: the tables within 0.5 of a 16-bit step, 7.6e-6, of the exact functions).
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. If the 16-bit tolerance is not met, enlarge the tables, and record the sizes used in the handover. **Step 4:** Run → PASS. Commit: `feat(engine): perceptual encoding for tone tools`.

---

### Task 5: Per-channel tone: colour balance, Levels, curves

**Files:**
- Create: `crates/pe-engine/src/tone/{balance.rs,levels.rs,curve.rs}`
- Test: inline

**Interfaces:**
```rust
/// Linear gains for R, G, B (call C7): temperature t moves red by 2^(t/200)
/// and blue by 2^(-t/200); tint m moves green by 2^(-m/200). The three are
/// then divided by the working-space luminance of (gain_r, gain_g, gain_b),
/// so a neutral grey keeps its brightness.
pub fn balance_gains(b: &Balance) -> [f32; 3];
/// One Levels channel on a perceptual value: clamp((v - in_black) / (in_white - in_black), 0, 1)
/// raised to 1/gamma, then mapped onto out_black..out_white (either order).
pub fn levels(ch: &LevelsChannel, v: f32) -> f32;
impl Curve {
    /// Natural cubic spline through the points (second derivative 0 at both
    /// ends), the result clamped to 0..=1. Below the first point's x it gives
    /// the first point's y; above the last, the last's.
    pub fn eval(&self, x: f32) -> f32;
}
```
- [ ] **Step 1:** Write tests:
  - Balance: `zero_balance_is_unit_gains`; `warmer_raises_red_over_blue`; `neutral_brightness_is_kept` (luminance of the gains is 1 within 1e-6 across the range).
  - Levels: `identity_levels_is_identity_within_0_to_1`; `levels_known_values` (in 0.2–0.8, gamma 1: 0.5 → 0.5, 0.2 → 0, 0.8 → 1; gamma 2: 0.5 → 0.5^(1/2)); `levels_edges` (gamma 0.10 and 9.99; output black above output white inverts; values outside the input range clip).
  - Curve: `identity_curve_is_identity`; `the_spline_passes_through_every_point`; `flat_beyond_the_end_points`; `s_curve_is_symmetric_and_monotone` (points (0,0), (0.25,0.15), (0.75,0.85), (1,1)); `a_steep_curve_clamps_to_0_and_1`; `sixty_four_points_evaluate`.
- [ ] **Step 2:** Run `cargo test -p pe-engine tone::` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(engine): colour balance, Levels and curves maths`.

---

### Task 6: Cross-channel tone: saturation and vibrance, black-and-white, toning

**Files:**
- Create: `crates/pe-engine/src/tone/colour.rs`
- Test: inline

**Interfaces** (all on perceptual R, G, B in 0..=1; `L` is the perceptual luminance `0.2880 r + 0.7119 g + 0.0001 b`, the working space's own weights; call C5):
```rust
/// Saturation s in -100..=100: c' = L + (c - L)(1 + s/100). Vibrance v: the
/// same, with v scaled by (1 - sat) where sat = (max - min) of the pixel, and
/// halved where the pixel's hue lies in the skin range (20° to 50°, fading over 10° each side).
pub fn saturate(px: [f32; 3], s: &Saturation) -> [f32; 3];
/// Monochrome from linear R, G, B: (r·red + g·green + b·blue) / 100, the
/// same value in all three channels. Linear in, linear out.
pub fn bw_mix(px_linear: [f32; 3], m: &BwMix) -> f32;
/// A tint of grey value L (perceptual): hue and strength from the shadows
/// tint below the balance point and the highlights tint above it (both the
/// same when not split), with strength largest in the mid-tones (4·L·(1-L)),
/// keeping L.
pub fn tone_grey(l: f32, t: &Toning) -> [f32; 3];
```
- [ ] **Step 1:** Write tests: `zero_saturation_is_identity`; `minus_100_saturation_is_grey`; `vibrance_moves_muted_more_than_saturated`; `vibrance_spares_skin` (a skin-hue pixel moves at most half as far as a blue one of the same saturation); `neutral_mix_matches_luminance`; `mix_of_a_neutral_grey_keeps_it` (any preset in call C4 whose sum is 100); `toning_keeps_luminance` (within 1e-4); `toning_strength_zero_is_grey`; `split_toning_uses_each_hue_on_its_side`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(engine): saturation, vibrance, black-and-white mix and toning maths`.

---

### Task 7: The tone stage

**Files:**
- Create: `crates/pe-engine/src/tone/stage.rs`
- Modify: `crates/pe-engine/src/tone/mod.rs`, `lib.rs`
- Test: `crates/pe-engine/tests/tone.rs`

**Interfaces:**
```rust
impl Tone {
    /// Nothing to do: every group off or neutral. `gray` scans ignore the
    /// colour-only groups (balance, saturation, black-and-white).
    pub fn is_identity(&self, gray: bool) -> bool;
    /// 3 if toning makes a grey scan colour; else the scan's own.
    pub fn output_channels(&self, scan_channels: u8) -> u8;
}
pub struct ToneStage { .. }
impl ToneStage {
    /// `None` when `tone.is_identity(..)`: callers then skip tone entirely.
    pub fn new(tone: &Tone, scan_channels: u8) -> Option<Arc<ToneStage>>;
    pub fn in_channels(&self) -> u8;  pub fn out_channels(&self) -> u8;
    /// `src`: n pixels of linear working data; `dst`: n pixels of `out_channels`, linear.
    pub fn apply(&self, src: &[f32], dst: &mut [f32]);
    /// For eyedroppers, the curve marker and the histogram: one pixel's
    /// perceptual values at Levels' input, at Curves' input and at the end.
    pub fn trace(&self, px: &[f32]) -> ToneTrace;
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneTrace { pub levels_in: [f32; 3], pub curves_in: [f32; 3], pub out: [f32; 3] }
/// The slow, exact order of design 4.2 [C], pixel by pixel, with no tables. For tests.
#[doc(hidden)] pub fn reference_tone(tone: &Tone, scan_channels: u8, px: &[f32]) -> Vec<f32>;
```
- Order (design 4.2 [C], call C6 for Levels and Curves): balance gains (linear) → encode → Levels (each channel's own, then master) → Curves (own, then master) → [saturation and vibrance] → decode → [black-and-white] → [toning: encode L, tint, decode]. A group that is off, or neutral, is left out.
- Compilation: balance, Levels and Curves are per channel, so each channel's chain is compiled into one table indexed by linear input over 0..=x_max, with 65,537 entries and linear interpolation (x_max = 1 / the smallest gain, at least 1). Beyond x_max, the end value (Levels and Curves clip at 1). Below 0, the value at 0. With Levels and Curves both neutral but balance set, the table is just the gains (no clipping), so a balance-only edit doesn't clip highlights.
- Grey scans: one table; colour-only groups ignored; toning makes three channels.

- [ ] **Step 1:** Write tests: `identity_has_no_stage` (default `Tone`, and every group switched off with values set); `stage_matches_the_reference` (for a list of ten fixed `Tone`s covering every group alone and all together, on a 64³ grid of linear inputs over 0..=1.2 and the extremes, `apply` within 0.5 of a 16-bit step in perceptual terms of `reference_tone`); `grey_scan_ignores_colour_groups`; `toning_a_grey_scan_gives_three_channels`; `trace_points_at_each_tool`; `balance_alone_does_not_clip`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(engine): the tone stage, compiled per scan`.

---

### Task 8: Tone in the screen, export and preview

**Files:**
- Modify: `crates/pe-engine/src/{render.rs,export.rs}`
- Test: `crates/pe-engine/tests/{render.rs,export.rs,golden.rs,samples.rs}`; two new golden files

**Interfaces and changes:**
- `Renderer` keeps the last `(Tone, channels) → Arc<ToneStage>` and builds a new one only when tone changes.
- `display_tile`: after gathering each working row, `stage.apply` into a row of `out_channels`. `display_transform` is keyed by **(display profile hash, source channels)**, since a toned grey scan needs an RGB-in transform.
- `working_rows` is unchanged (it stays before tone). `write_pixels` applies the stage after `working_rows` and before `convert_and_send`; `src_ch` becomes `stage.out_channels()`.
- `resolve_export(spec, w, h, channels)` is given the channels after tone, not `level.channels`.
- `resolve_output_profile`: **Source** for a toned grey scan is Adobe RGB (call C3). A colour scan with black-and-white on may be written in Gray Gamma 2.2 (`FromWorking` RGB → grey). The error "a colour scan can't be written in a greyscale profile yet" stays only for a colour photo with black-and-white off.
- `render_preview` applies the stage, so the strip shows the edited look.

- [ ] **Step 1:** Write tests (the first one before any code change, as it says):
  - `identity_tone_leaves_every_stage_1_output_alone`: **before changing any code in this task**, write the test with the BLAKE3 hashes of the display tiles (sRGB and Display P3, each level), the 16-bit and 8-bit exports and the preview of the three stage 1 golden documents, computed by the code as it is. It passes then; it must still pass after the change, with `tone: Tone::default()` and with every tone group switched off. The existing `golden.rs` also passes unchanged.
  - `screen_and_export_agree_with_tone_set`: with a non-trivial `Tone`, a level-0 display tile in sRGB and an sRGB 8-bit export of the same scan agree pixel for pixel within one step (dither).
  - `toned_grey_scan_becomes_rgb_everywhere`: display tile colour; TIFF export is RGB in Adobe RGB under **Source**; JPEG export is RGB; preview is colour.
  - `bw_colour_scan_can_be_written_grey`: black-and-white on, Gray Gamma 2.2 output → a one-channel TIFF.
  - `preview_shows_the_edited_look`.
  - Golden: two new documents, `tone_colour` (balance, Levels, Curves, saturation on the 8-bit sRGB fixture) and `tone_bw_toned` (black-and-white, split toning on the 16-bit fixture), written once with `PE_REGEN_GOLDEN=1`, Mac, debug and release.
  - `samples.rs`: each sample also exports with a fixed non-trivial `Tone`, reads back, and is left byte for byte unchanged.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS, including `cargo test --release -p pe-engine --test golden --test samples` with samples. Commit: `feat(engine): tone on screen, in export and in the preview`.

---

### Task 9: Redraw speed (before any panel)

Design 13: a tone slider drag at fit view must draw at least 15 updates a second on the laptop (30 on the Mac). Stage 1 found Little CMS's float transform (`FromWorking::apply`) to be half the export's time, and `display_tile` makes the same call for every row. This task measures first, and builds the fast path only if it is needed.

**Files:**
- Modify: `crates/pe-engine/examples/open_bench.rs` (or a new `examples/redraw_bench.rs`), `crates/pe-app/src/debug.rs`
- Possibly create: `crates/pe-color/src/fast_display.rs`

**Interfaces:**
- `redraw_bench <scan>`: builds the fit-view tiles for a 1920×1080 window at the fit level, all in parallel as the worker does, with a non-trivial `Tone`, 20 times with a different tone each time (so no tile is reused), and prints the median time per full redraw and the implied updates a second.
- `--debug` readout: a new line, **edits drawn per second**: the number of generations whose last visible tile arrived, in the last second.
- If needed: `FastDisplay::new(display: &IccProfile) -> Option<FastDisplay>` for matrix-and-curve display profiles (most screens: sRGB, Display P3): a 3×3 matrix from linear ProPhoto to the display's linear RGB, then the display's inverse tone curve from a table. `None` for any other kind of profile, which keeps Little CMS.

- [ ] **Step 1:** Add the bench and the readout. Run on the Mac with the samples (`35mm-colour/Lots.tif`, `120-colour/BAD.tif`, the strip) and record the figures in the results file.
- [ ] **Step 2:** On the PC: the same bench on the laptop. Record.
- [ ] **Step 3:** If the laptop is at or above 15 a second (and the Mac at 30): record and stop here. Otherwise:
  - write `fast_display_matches_lcms` (for sRGB and Display P3, a 64³ grid of working values: within 0.5 of an 8-bit step of `FromWorking`) → FAIL;
  - implement `FastDisplay` and use it in `display_tile` when available → PASS;
  - bench again on both machines.
  - If still short, the second step is showing a coarser pyramid level while a slider moves (design 4.4); measure again.
  - If still short after both, stop and report the figures to Ste before building panels.
- [ ] **Step 4:** Gates. Commit: `perf: redraw speed for tone edits, measured` (and `feat(color): fast display path` if built).

---

### Task 10: The histogram

**Files:**
- Create: `crates/pe-engine/src/histogram.rs`
- Modify: `crates/pe-app/src/worker.rs`
- Test: `crates/pe-engine/tests/render.rs`; inline worker tests

**Interfaces:**
```rust
#[derive(Clone, Debug, PartialEq)]
pub struct Histogram {
    /// 256 bins over perceptual 0..=1 of the final image (call C10).
    pub red: [u32; 256], pub green: [u32; 256], pub blue: [u32; 256], pub luma: [u32; 256],
    pub pixels: u64,
    /// Pixels with any channel at or below 0, or at or above 1.
    pub clipped_shadows: u64, pub clipped_highlights: u64,
}
impl Renderer { pub fn histogram(&self, doc: &EditDoc, level: u8) -> Result<Histogram, EngineError>; }
// worker
pub enum Job { .., Histogram { request: TileRequest, level: u8 } }   // the latest replaces any waiting
pub enum Done { .., Histogram { generation: u64, histogram: Histogram } }
```
- Computed from the fit-view level (design 8): the level the viewer uses at fit for the current window. It reads cached working tiles, so after the first draw it costs only the tone stage and the counting. On a grey scan, all four sets of bins are the same. "Inside the crop" is the whole image until crop arrives in stage 7.
- The worker runs at most one histogram at a time. A newer request replaces a waiting one, and a result for an old generation is dropped.

- [ ] **Step 1:** Write tests: `histogram_counts_every_pixel_once`; `histogram_of_known_values` (a generated scan with three known colours: the bins land where `encode` says); `histogram_follows_tone` (Levels input white 0.5 → everything at or above 0.5 lands in bin 255 and counts as clipped highlights); `histogram_of_a_tiny_scan` (1×1 and 1×600); `only_the_latest_histogram_is_made` (worker).
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat: histogram of the final image`.

---

### Task 11: Drag as one undo step; the right-hand panel; Levels and the histogram on screen

**Files:**
- Create: `crates/pe-app/src/panels/{tool_panel.rs,histogram.rs,levels.rs}`
- Modify: `crates/pe-app/src/{session.rs,photo_state.rs,app.rs}`
- Test: `crates/pe-app/tests/persistence.rs` (drag tests), inline tests for the panels' pure parts

**Interfaces:**
```rust
pub enum Action { ..,
    /// One step of a drag: these collapse into one undo step until `EndDrag`.
    EditDrag { tag: &'static str, edit: Box<dyn FnOnce(&mut EditDoc)> },
    EndDrag,
}
impl PhotoState { pub fn edit_dragging(&mut self, tag: &'static str, f: impl FnOnce(&mut EditDoc)); pub fn end_drag(&mut self); }
// tool_panel.rs: the shared frame every tool uses
pub struct ToolPanel { pub title: &'static str, pub open: bool }
pub enum PanelChange { On(bool), Reset }
pub fn tool_panel<R>(ui: &mut Ui, panel: &mut ToolPanel, on: bool, body: impl FnOnce(&mut Ui) -> R) -> (Option<PanelChange>, Option<R>);
// levels.rs
pub enum LevelsChannelPick { Master, Red, Green, Blue }
pub enum Eyedropper { Black, Grey, White }   // what each does: Task 12
pub enum ToolKind { Levels, Curves }
pub struct LevelsView<'a> { pub levels: &'a Levels, pub pick: LevelsChannelPick, pub histogram: Option<&'a Histogram>, pub gray: bool }
pub enum LevelsChange { Set { channel: LevelsChannelPick, value: LevelsChannel, dragging: bool }, Pick(LevelsChannelPick), Eyedropper(Eyedropper) }
pub fn levels_ui(ui: &mut Ui, view: &LevelsView) -> Option<LevelsChange>;
```
- `EditDrag` goes through `History::commit_coalesced` (already tested in stage 1) and, like `Edit`, through `remember_film`. `Undo`, `Redo`, switching photo or version, and closing all end an open drag first. Autosave stays debounced (500 ms), so a drag saves once after it ends.
- Panel order down the right side (design 11.1): histogram; **Levels (open)**; Film setup; Colour balance; Curves; Saturation; B&W and toning. Versions stay where they are. All but Levels and the histogram start closed. Colour-only panels are hidden for grey scans (design 4.2).
- Levels panel: a channel picker (Master, Red, Green, Blue; Master only on grey); the histogram of the picked channel; under it, three input handles (black, grey, white) on a 0 to 255 scale, with gamma shown as 0.10 to 9.99; an output gradient with two handles; numeric fields for all five values; the three eyedropper buttons (Task 12); the panel's on/off and reset. A handle drag sends `dragging: true`, and the mouse up sends `EndDrag`. The grey handle stays between black and white as they move, as in Photoshop.
- Histogram widget: R, G, B overlaid (or one grey) plus luminance, at the top of the panel; corner buttons for the clipping overlay (Task 12).

- [ ] **Step 1:** Write tests: `a_drag_is_one_undo_step` (30 `EditDrag` then `EndDrag`; one `Undo` returns to before); `undo_mid_drag_ends_the_drag_first`; `switching_photo_mid_drag_ends_the_drag`; `a_drag_saves_once_after_it_ends`; for the Levels panel's pure mapping, `handle_positions_round_trip` and `grey_handle_follows_black_and_white`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS; hand check on the Mac: the panel order, Levels dragging, undo. Commit: `feat(app): Levels and the histogram; a drag is one undo step`.

---

### Task 12: Samples from the image, eyedroppers, the clipping overlay

**Files:**
- Create: `crates/pe-app/src/tools.rs`
- Modify: `crates/pe-engine/src/render.rs`, `crates/pe-app/src/{worker.rs,view/viewer.rs,view/transform.rs,panels/levels.rs}`
- Test: `crates/pe-engine/tests/render.rs`; inline tests

**Interfaces:**
```rust
impl Renderer {
    /// The average of a (2r+1)² square around (x, y) in output coordinates
    /// at `level`, traced through the tone stage.
    pub fn sample(&self, doc: &EditDoc, level: u8, x: u32, y: u32, radius: u32) -> Result<ToneTrace, EngineError>;
    pub fn display_tile_with(&self, doc: &EditDoc, id: TileId, display: &IccProfile, overlay: Overlay) -> Result<DisplayTile, EngineError>;
}
#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct Overlay { pub clipping: bool }
impl ViewTransform { pub fn image_at(&self, screen: [f32; 2]) -> [f32; 2]; }   // public; the inverse of image→screen
pub enum ImageTool { None, Eyedropper { panel: ToolKind, which: Eyedropper }, CurvePoint }   // Eyedropper, ToolKind: Task 11
pub enum SamplePurpose { Eyedropper(ToolKind, Eyedropper), CurveMarker, CurvePoint }
pub enum Job { .., Sample { request: TileRequest, level: u8, at: [u32; 2], purpose: SamplePurpose } }
pub enum Done { .., Sampled { purpose: SamplePurpose, trace: ToneTrace } }
```
- Sampling radius 2 at the level on screen (a 5 × 5 average). The UI thread never reads pixels: the viewer turns the pointer into image coordinates and asks the worker.
- Levels eyedroppers (on the sampled Levels input, per channel R, G, B): **Black** sets each channel's input black to the sample's value; **White** sets each channel's input white; **Grey** sets each channel's gamma so that the sample's value maps to the sample's own luminance (so it comes out neutral). On a grey scan, only master black and white are offered. Each click is one undo step. Esc or another tool ends the eyedropper.
- Clipping overlay: with `Overlay.clipping`, a pixel whose final linear value has any channel at or above 1 is drawn red, and any channel at or below 0 is drawn blue (call C9). The toggle is part of the tile request, so tiles redraw when it changes.

- [ ] **Step 1:** Write tests: `sample_averages_the_square` (known colours); `sample_at_the_edge_uses_what_exists`; `sample_follows_turns` (a turned image samples the right source pixel); `black_eyedropper_sets_input_blacks`, `white_eyedropper_sets_input_whites`, `grey_eyedropper_neutralises_the_sample` (the sampled pixel's traced output has R = G = B within 1e-3); `clipping_overlay_marks_only_clipped_pixels` (nothing clipped: the tile is the same as without overlay; all clipped: every pixel marked); `image_at_inverts_the_transform`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat: eyedroppers, image samples and the clipping overlay`.
- [ ] **Step 5: The milestone check** (above), on both machines, with the results in the results file and the handover. On the PC: the four gates (the Windows count recorded), `golden` and `samples` in release, and the redraw readings. Problems found here are fixed before Task 13.

---

### Task 13: The curve editor

**Files:**
- Create: `crates/pe-app/src/panels/curves.rs`
- Test: inline tests of the editor's pure state (`CurveEditor`), separate from drawing

**Interfaces:**
```rust
pub enum CurveChannel { Master, Red, Green, Blue }
/// The editor's state, kept by the app between frames; drawing is a thin layer over it.
pub struct CurveEditor { pub channel: CurveChannel, pub selected: Option<usize>, drag: Option<Drag> }
pub struct CurveKey { pub key: CurveKeyKind, pub shift: bool }
pub enum CurveKeyKind { Left, Right, Up, Down, Delete, NextPoint }
pub enum CurveEdit { SetPoints { channel: CurveChannel, points: Vec<[f32; 2]>, dragging: bool }, EndDrag, ResetChannel(CurveChannel), ResetAll }
impl CurveEditor {
    pub fn press(&mut self, curve: &Curve, at: [f32; 2]) -> Option<CurveEdit>;   // on a point: select; on empty space: add a point on the curve at that x, selected
    pub fn drag_to(&mut self, curve: &Curve, at: [f32; 2]) -> Option<CurveEdit>; // move the selected point, between its neighbours' x; off the box by more than 0.1: removes it (not an end point)
    pub fn release(&mut self) -> Option<CurveEdit>;
    pub fn key(&mut self, curve: &Curve, key: CurveKey) -> Option<CurveEdit>;   // arrows: 1/255 (Shift: 10/255); Delete/Backspace: remove; Tab: next point
    pub fn set_numbers(&mut self, curve: &Curve, input: u8, output: u8) -> Option<CurveEdit>;  // the fields, on 0..=255
}
```
- Drawing: a square plot with quarter grid lines; the picked channel's histogram drawn faintly behind; the curve from `Curve::eval` (the same spline the engine uses); points as small squares, the selected one filled; the input/output fields for the selected point; channel picker (Master only on grey); eyedropper buttons; channel reset and whole-tool reset; a presets menu (Task 18). A drag sends `dragging: true` and ends with `EndDrag`, so it is one undo step. At most 64 points: a press that would add the 65th does nothing.
- Keyboard focus: the editor takes arrow, Delete and Tab keys only while the pointer is over it or it was the last thing clicked.

- [ ] **Step 1:** Write tests: `click_on_empty_space_adds_a_point_on_the_curve`; `click_on_a_point_selects_it`; `a_point_cannot_pass_its_neighbours`; `dragging_off_the_box_removes_it`; `end_points_cannot_be_removed`; `arrow_keys_nudge`; `delete_removes_the_selected_point`; `numbers_move_the_point`; `the_sixty_fifth_point_is_not_added`; `a_drag_is_one_edit_stream_then_end`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS; hand check on the Mac. Commit: `feat(app): the curve editor`.

---

### Task 14: Curves on the image: drag, live marker, eyedroppers

**Files:**
- Modify: `crates/pe-app/src/{tools.rs,panels/curves.rs,view/viewer.rs}`
- Test: inline

- **Live marker:** while the pointer is over the image and the Curves panel is open, the worker samples the pixel under it (at most one sample waiting; a newer position replaces it). The editor draws a vertical line at the sample's Curves input for the picked channel, and a dot where the curve sends it.
- **On-image adjustment** (`ImageTool::CurvePoint`, a button in the panel): pressing on the image samples the Curves input there. It adds a point at that input on the picked channel's curve, or takes the point already within 2/255 of it. Dragging up and down moves its output (one image-height drag = the full range), as one undo step.
- **Eyedroppers:** **Black** and **White** move each of R, G, B's curve end points so that the sample's value maps to 0 or 1. **Grey** adds or moves a point on each of R, G, B at the sample's value, with output at the sample's luminance. Each click is one undo step.

- [ ] **Step 1:** Write tests: `on_image_press_adds_a_point_at_the_sampled_input`; `pressing_near_an_existing_point_takes_it`; `vertical_drag_moves_the_output`; `curve_black_and_white_eyedroppers_move_the_end_points`; `curve_grey_eyedropper_neutralises_the_sample` (traced output R = G = B within 1e-3); `marker_follows_the_latest_sample_only`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS; hand check. Commit: `feat(app): curves on the image, live marker and eyedroppers`.

---

### Task 15: Colour balance; saturation and vibrance

**Files:**
- Create: `crates/pe-app/src/panels/{balance.rs,saturation.rs}`
- Test: inline

- Colour balance: Temperature and Tint sliders, -100 to +100, with a blue-to-yellow and green-to-magenta track; numeric fields; on/off; reset. Hidden for grey scans.
- Saturation and Vibrance: two sliders, -100 to +100; on/off; reset. Hidden for grey scans.
- Every slider drag is `EditDrag` with its own tag, then `EndDrag`. A double-click on a slider resets that slider.

- [ ] **Step 1:** Write tests: `sliders_clamp_to_their_range`; `double_click_resets_one_slider`; `panels_hidden_for_grey`. **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; hand check. Commit: `feat(app): colour balance, saturation and vibrance panels`.

---

### Task 16: Black-and-white and toning

**Files:**
- Create: `crates/pe-app/src/panels/bw_toning.rs`
- Test: inline

- Black-and-white (colour scans only): an on/off switch that is the conversion itself; Red, Green and Blue mix sliders (-200 to +300 %), showing their sum; presets Neutral, Red filter, Orange filter, Yellow filter, Green filter (call C4).
- Toning: offered when the photo is black-and-white (a grey scan, or B&W on; call C2), otherwise shown disabled with "Turn on black-and-white to tone". Hue and Strength; a Split option with a second Hue and Strength for the shadows and a Balance slider; presets Sepia, Selenium, Cyanotype blue (call C8).

- [ ] **Step 1:** Write tests: `presets_set_the_documented_values`; `toning_needs_black_and_white_on_a_colour_photo`; `toning_is_offered_on_a_grey_scan`. **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; hand check on a colour and a grey scan. Commit: `feat(app): black-and-white and toning panels`.

---

### Task 17: Before and after

**Files:**
- Create: `crates/pe-app/src/before_after.rs`
- Modify: `crates/pe-app/src/{view/viewer.rs,app.rs,shortcuts.rs}`
- Test: inline

- "Before" is the document with every tone group off; film setup, input profile and turns are kept (call C1).
- **Hold `\`** (backslash): the whole view shows before while it is held. A badge says "Before".
- **Split view** (a top-bar button, and `Shift+\`): before on the left, after on the right, with a draggable divider (starting in the middle). Both halves come from the same tile grid. The viewer asks for tiles for both documents, and each half is drawn clipped to its side. The before tiles are a separate generation stream, so a slider drag redraws only the after side.
- Each tool panel's own on/off switch (Task 11) gives before/after for that one tool.

- [ ] **Step 1:** Write tests: `before_document_keeps_film_profile_and_turns`; `split_draws_each_side_from_its_own_document` (the viewer's tile choice for a given divider); `holding_the_key_shows_before_and_releasing_restores`. **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; hand check, including the redraw rate in split view. Commit: `feat(app): before and after`.

---

### Task 18: Saved settings, copy from the previous photo, curve presets

**Files:**
- Create: `crates/pe-app/src/settings_presets.rs`
- Modify: `crates/pe-app/src/{session.rs,app.rs,panels/curves.rs}`
- Test: `crates/pe-app/tests/settings.rs`

**Interfaces:**
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Group { Balance, Levels, Curves, Saturation, BwToning }   // negative conversion and sharpening join in later stages
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingsPreset { pub name: String, pub format: u32, pub groups: GroupValues }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)] #[serde(default)]
pub struct GroupValues { pub balance: Option<Balance>, pub levels: Option<Levels>, pub curves: Option<Curves>, pub saturation: Option<Saturation>, pub bw: Option<BwMix>, pub toning: Option<Toning> }
pub fn preset_folder(dirs: &AppDirs) -> PathBuf;   // Documents/PhotoEditor/Presets (design 5.4)
pub fn save_preset(folder: &Path, preset: &SettingsPreset) -> Result<PathBuf, String>;   // on the worker
pub fn load_presets(folder: &Path) -> Vec<Result<SettingsPreset, (PathBuf, String)>>;      // on the worker
pub fn apply(groups: &GroupValues, doc: &mut EditDoc, gray: bool);
pub enum Action { .., ApplySettings(GroupValues), CopyFromPrevious(Vec<Group>) }
```
- "Save settings…" names the preset and ticks which groups go in (design 5.4: heals, Newton areas and geometry never do). Files are JSON, at most 64 KB, read through the bounded readers and `Tone::validate`. A file that fails is listed as unusable with the reason, and never applied.
- "Apply settings…" applies a preset's groups as one undo step. On a grey photo, colour-only groups are skipped and toning still applies (Review Focus 7).
- "Copy from previous photo" applies the chosen groups from the last photo whose tone was edited in this session, as one undo step. The session remembers that photo's tone when you switch away from it.
- Curve presets: the Curves panel's menu lists the presets that hold Curves, and saves the current curves as a preset holding only Curves (call C11).
- File reading and writing happen on the worker.

- [ ] **Step 1:** Write tests: `save_then_load_round_trips`; `bad_preset_files_are_refused` (empty, 10 MB, not JSON, unknown group, out-of-range value, 10,000 curve points); `apply_is_one_undo_step`; `colour_settings_on_a_grey_photo_apply_what_fits`; `copy_from_previous_photo_uses_the_last_one_edited`; `a_preset_never_holds_film_profile_or_turns`.
- [ ] **Step 2:** Run `cargo test -p pe-app --test settings` → FAIL. **Step 3:** Implement. **Step 4:** PASS; hand check, including copying a preset file from the Mac to the PC. Commit: `feat(app): saved settings and copy from previous photo`.

---

### Task 19: Shortcuts, the top bar, the thumbnail cache

**Files:**
- Modify: `crates/pe-app/src/{shortcuts.rs,app.rs,strip/thumbs.rs}`
- Test: inline, `crates/pe-app/tests/strip.rs`

- Shortcuts (design 11.3, Photoshop's where a match exists; Cmd on the Mac, Ctrl on Windows): **Cmd+L** opens and scrolls to Levels; **Cmd+M** opens and scrolls to Curves; **Cmd+Shift+B** opens Colour balance; **Cmd+U** opens Saturation; **Cmd+Alt+Shift+B** opens Black-and-white; **`\`** hold for before; **Shift+`\`** split view. Stage 1's shortcuts stay. The full table goes in the handover.
- The top bar stays on one row with a long file name or notices: the file name shortens with an ellipsis, with the full name on hover, and notices collapse into a badge count with a list on click (stage 1 open item: *Export…* moved).
- The thumbnail cache is trimmed: on start-up (on the worker), cached thumbnails beyond 200 MB in total, oldest first, are removed. They are the app's own files in its own cache folder (stage 1 open item). Never anything outside that folder.

- [ ] **Step 1:** Write tests: `shortcut_table_has_no_clashes`; `long_name_keeps_the_bar_one_row` (the layout function's pure part); `cache_trim_removes_oldest_beyond_budget_and_nothing_else`. **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS. Commit: `feat(app): stage 2 shortcuts, one-row top bar, thumbnail cache trimmed`.

---

### Task 20: Checks and stage acceptance

- [ ] **Step 1:** Mac: the four gates; `cargo test --release -p pe-engine --test golden --test samples` with samples (the stage 1 golden files unchanged, the two tone files exact). Record in a new results file, `2026-11-14-stage-2-results.md` (and PLAIN).
- [ ] **Step 2:** PC: the same, plus the two tone golden files matched on Windows (the Mac and PC must agree).
- [ ] **Step 3:** Speed on the laptop, with `--debug`:
  - fit-view tone drag on `BAD.tif`, `Lots.tif` and the strip: edits drawn per second ≥ 15 (Mac ≥ 30);
  - pan and zoom ≥ 30 frames a second;
  - export of a toned 120 frame < 30 s;
  - peak memory with a 120 HDRi RAW and the histogram < 2.5 GB.
  Every number is recorded against its target.
- [ ] **Step 4:** Photoshop comparisons (calls C6 and C10), Ste on both machines: the same Levels numbers, and the same Curves points (entered by number), on one scan in both programs. The results should look the same at 100%. Differences are recorded, and fixed if they matter to Ste.
- [ ] **Step 5:** Ste's acceptance (design 15, row 2): on both machines, Ste takes an 8-bit colour scan and an 8-bit black-and-white scan from open to exported final with tone and colour he is happy with, without Photoshop, using saved settings on a second frame of the same roll.
- [ ] **Step 6:** The Mac and PC stage reviews (as for stage 1), then the independent review of stage 2. Ste then decides on stage 2.

---

## Calls for Ste

Choices the design leaves open, made here so building can start. Each can be changed before or during the build. The PLAIN companion explains each.

| # | Call | Where |
|---|---|---|
| C1 | "Before" means every tone tool off, with film setup, colour profile and turns kept. Hold `\` to see it; `Shift+\` (or a button) for a split view with a draggable divider. | Task 17 |
| C2 | Toning is offered only when the photo is black-and-white (a grey scan, or black-and-white turned on). | Task 16 |
| C3 | A toned greyscale scan exported with "Source" profile is written in Adobe RGB. A colour photo turned black-and-white may be written as greyscale (Gray Gamma 2.2) if chosen. | Task 8 |
| C4 | Black-and-white mix: Neutral is R 29, G 71, B 0 (the working colours' true brightness). Filters: Red 90/20/−10, Orange 70/40/−10, Yellow 45/65/−10, Green 0/110/−10. Each adds to 100, so grey stays grey. | Tasks 3, 16 |
| C5 | Saturation and vibrance work on the perceptual values. Vibrance does half as much to skin-coloured hues. | Task 6 |
| C6 | In Levels and Curves, each colour channel's own setting applies first, then the master, as in Photoshop. To be confirmed by eye against Photoshop at the milestone. | Tasks 7, 12 |
| C7 | Temperature and tint: the slider ends (±100) move red against blue, or green, by half a stop, keeping overall brightness. Judged by eye; easy to retune. | Task 5 |
| C8 | Toning presets: Sepia (hue 35°, 30 %), Selenium (hue 320°, 15 %), Cyanotype blue (hue 210°, 60 %). | Task 16 |
| C9 | Clipping overlay: clipped highlights red, clipped shadows blue (Lightroom's colours). Switched on from the histogram's corners. | Task 12 |
| C10 | The histogram shows the final image in the same scale as Levels (the perceptual encoding), from the picture size that fits the window. | Task 10 |
| C11 | "Save and load curve presets" are saved settings holding only Curves, in the same Presets folder. | Task 18 |
| C12 | "Unlimited" curve points means up to 64 per curve (Photoshop allows 14), so a damaged file can't hold millions. | Task 3 |

## Open items from stage 1

| Item | In this plan? |
|---|---|
| S2-F1, S2-F2, S2-F3 (export) | Yes, Task 1 |
| R6-M1's remainder (display diagnostic, failing tiles) | Yes, Task 2 |
| The top bar wraps onto several rows | Yes, Task 19 |
| The thumbnail cache is never trimmed | Yes, Task 19 |
| `quick_preview_reads_little` (needs a counting reader) | No: stays open |
| The Windows half of `scan_swapped_in_before_rename_is_refused` | No: stays open |
| The OneDrive turn-and-close check | No: stays open (needs OneDrive running, and Ste's say-so) |
| An independent read of stage 1's Tasks 5 and 6 | Offered to the stage 2 independent review |
| The stage 1 handover ("delete when stage 1 is finished") | Kept until Ste says; stage 2 has its own (Task 1) |

## Coverage of the design

| Design | Where |
|---|---|
| 4.2 [C] order: colour balance, Levels, Curves, saturation/vibrance, B&W, toning | Task 7 |
| 4.2 tone tools in a perceptual encoding; storage linear | Tasks 4, 7, 10 |
| 4.2 greyscale single-channel until toning or output; colour controls hidden | Tasks 7, 8, 11, 15, 16 |
| 4.3 tone edits re-render from cached tiles | Tasks 8, 9 |
| 4.4 a slider shows a coarser level first if needed | Task 9 (step 3) |
| 4.5 a slider drag is one undo step | Task 11 |
| 5.4 saved settings: groups, apply as one step, copy from previous photo, Presets folder | Task 18 |
| 8 histogram (final image, RGB + luminance, clipping overlay) | Tasks 10, 11, 12 |
| 8 Levels first, under the histogram, open, most attention | Tasks 11, 12; the first milestone |
| 8 Levels: input black/gamma/white, output black/white, master + R/G/B, three eyedroppers | Tasks 5, 11, 12 |
| 8 Curves: every item of the confirmed list | Tasks 5, 13, 14, 18 |
| 8 colour balance; saturation and vibrance; B&W mix and presets; toning, presets, split | Tasks 5, 6, 15, 16 |
| 8 every panel: on/off and reset | Task 11 (`tool_panel`), every panel task |
| 11.1 panel order; before/after by key and split view | Tasks 11, 17 |
| 11.3 the shortcut table for stage 2 | Task 19 |
| 12.1 unit tests, golden renders, sample checks, both machines, Ste's eye | Every task; Tasks 8, 20 |
| 13 tone slider at least 15 updates a second (30 on the Mac) | Tasks 9, 20 |
| 15 row 2 "done when" | Task 20, step 5 |
