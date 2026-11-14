# Stage 2: Tone and Colour Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ste can take an 8-bit scan from open to an exported final with tone and colour he is happy with, without Photoshop: histogram, Levels (first and best), Curves, colour balance, saturation and vibrance, black-and-white conversion and toning, saved settings, and before/after, on the Mac and the Windows laptop.

**Architecture:** A tone stage in `pe-engine` runs after the cached working tiles and before the output transform, in the fixed order of design 4.2 [C]. Colour balance is a per-channel gain in linear light. Levels and Curves are per-channel functions of the perceptual value, compiled into one table per channel **indexed by the perceptual value** *(A3)*. Saturation and vibrance, the black-and-white mix and toning run per pixel after that. Tone-shaped tools present and compute in a perceptual encoding of the working space (the sRGB tone curve on the working primaries); storage stays linear. One `ToneStage` serves the screen, export, the stored preview, the histogram and eyedropper samples, so they cannot drift apart. A document with no tone set skips the stage entirely, so stage 1's exports and previews stay byte for byte the same. `pe-app` adds the right-hand tool panels, the histogram, eyedroppers, on-image curve adjustment, before/after and saved settings.

**Tech Stack:** As stage 1 (Rust 2024, egui/eframe 0.37 on wgpu, lcms2, serde, rayon, blake3). No new crate is expected; anything new goes through `cargo add`, a licence check, and Ste's OK if it is outside the allow-list.

**Branch:** `stage-2-tone-colour`, from `main` at `1266056` (stage 1, accepted 14 November 2026).

**Reviewed:** in-house review 2026-11-14, three reviewers: engine and tone maths (findings **A1–A14**), app (**B1–B12**), safety, formats, tests and coverage (**R-C1–R-C18**). The findings, and what was done with each, are in `docs/Reviews/2026-11-14-in-house-review-stage-2-plan.md`. They are folded in below and marked where they apply, for example *(B1)*. The independent review comes next and will be recorded here.

**Spec:** `docs/superpowers/specs/2026-11-11-photo-editor-design.md`, sections 4.2, 4.3, 4.4, 4.5, 5.4, 8, 11, 12.1, 13 and 15 (row 2). The stage 1 sign-off conditions: `docs/Reviews/PhotoEditor-stage-1-final-signoff-verification.md`, Moderate Improvements.

## Global Constraints

Carried from stage 1, unchanged:

- The original scan is never opened for writing, never overwritten, never offered as an export target.
- `pe-io`, `pe-color`, `pe-engine` and `pe-sidecar` do not depend on `pe-app`, `egui`, `wgpu` or any windowing crate.
- No full-image `f32` buffer exists at any time. Float data exists per tile or per row band only.
- Permissive licences only (the stage 1 allow-list). Add crates with `cargo add`; commit `Cargo.lock`.
- Every public type derives `Debug`. Error enums derive `Debug, thiserror::Error`. Files under `tests/` begin with `#![allow(clippy::unwrap_used)]`.
- Colour: working space linear ProPhoto (ROMM), D50, `f32`, unbounded until quantisation. Conversions relative colorimetric with black-point compensation. All 8-bit output dithered as in stage 1.
- Greyscale scans stay single-channel through the engine. **New in stage 2:** they become three-channel at toning (design 4.2), as well as at display and JPEG output. A colour photo converted to black-and-white becomes **single-channel** at that point *(A2)*.
- User-facing errors are plain sentences saying what happened and what to do. No panic reaches the user from a bad file, a bad preset or a bad edits file.
- Sizes and counts read from a file are untrusted. Every list read from an edits file or a preset file is bounded while it is read, not after (the IH-14 rule).
- Temporary files belong to the operation that made them. **Export deletes nothing by name except its own temporary file** (decision 36). No task here adds a delete by name to export. The only new delete in this stage is the thumbnail cache trim (Task 19), which is fenced as that task says.
- None of Ste's photographs are committed. CI uses generated fixtures. Tests needing `samples/` skip when it is absent.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo deny check licenses` pass before every commit.
- CI runs only when asked, and only on Windows. The Mac runs the four gates before every commit; the PC runs them at each milestone.
- Pushing needs Ste's go-ahead. Merging into `main` needs Ste's say-so after he accepts the stage.

**The UI thread does no pixel work and no file I/O.** Stage 1 left these exceptions, named here *(B6, R-C6)*:
- the export window's `create_dir_all`, `is_the_scan`'s `canonicalize` and `dest.exists()` (Task 1 moves all three to the worker);
- the export window's preset list and save (`export/presets.rs`);
- the strip's folder listing (`strip/ui.rs`).

The last two stay as they are in this stage and are listed in the handover. Nothing new is added: stage 2's preset files, samples and histogram all run on the worker.

New for stage 2:

- **Tone values are always valid** *(A1, R-C5)*. One function, `Tone::make_valid` (Task 3), makes any tone valid. It replaces non-finite values with the default, clamps to range, orders Levels' input black below white, spaces curve points, and keeps at most 16 points. The panels, eyedroppers, applied presets and `PhotoState::edit` (before it commits) all pass through it. `Tone::validate` checks the same rules on read, comparing on the 0–255 grid (rounded), never with exact float differences. A failing edits file is corrupt; a failing preset is unusable.
- **Identity is free.** A document whose tone is identity (Task 7) exports and previews byte for byte as stage 1 did. Display tiles are byte for byte the same as stage 1 **until** the fast display path (Task 9), if it is built. Then they are re-baselined once, in their own reviewed commit, against Little CMS within half an 8-bit step *(A4)*. Exports and previews never use the fast path.
- **The stage 1 golden files are never rewritten** *(R-C1)*. `golden.rs` writes only the files named in `PE_REGEN_GOLDEN`, and refuses to overwrite an existing file unless it is named. Every task that touches rendering ends with `git diff --exit-code crates/pe-engine/tests/golden/` on the three stage 1 files.
- **One pipeline.** The screen, export, the stored preview, the histogram and samples all use the same `ToneStage`.
- **Edits files are format 3.** An older build refuses a format 3 file as too new (seen in Task 3, not assumed). Every format 1 and 2 file opens and saves as format 3.
- **Late replies never land on the wrong photo** *(B4, B5)*. Every worker reply that leads to an edit (samples, preset loads, destination checks) carries the photo, the version and the document it was asked for. If any no longer matches, the reply is dropped. Every drag carries a drag token in the same way.
- Performance targets (design 13), on the Windows laptop: everything stage 1 met stays met, and **a tone slider drag at fit view shows at least 15 updates a second (30 on the Mac), measured on the real drag path in the app** *(B1)*. A missed target is reported with the measured number, not relaxed.

## Review Focus

Inputs the design implies but its own examples do not exercise, most likely first. Each is pinned by a named test.

1. **Ste's existing format 2 edits files**: they open with default tone and save as format 3, with nothing else changed *(R-C2)*. → Task 3 `a_format_2_file_written_by_the_stage_1_code_opens_and_saves_as_format_3`.
2. **A slider dragged faster than the picture can redraw**: the picture still updates during the drag *(B1)*. → Task 9 `generations_faster_than_tiles_still_reach_the_screen`.
3. **An edits file from elsewhere with an absurd tone section**: a curve with 10,000 points, `NaN` gamma, `in_black` above `in_white`, strength 1e30. Refused while it is read, with no large allocation. → Task 3 `long_curves_are_refused_while_read`, `tone_values_out_of_range_make_the_file_corrupt`.
4. **A curve made in the editor, at the minimum spacing**: it saves and reopens *(A1)*. → Task 3 `every_point_spacing_the_editor_can_make_is_valid`.
5. **A held slider, or a late sample, after Undo or a photo switch**: it never edits the other photo or version, and never re-applies what was undone *(B4, B5)*. → Task 11 `a_drag_step_after_a_switch_is_refused`, `a_drag_step_after_undo_adds_no_step`; Task 12 `stale_sample_is_ignored_after_switch`.
6. **Default tone changes nothing**: the three stage 1 golden renders, the identity hashes and the sample checks pass unchanged. → Task 8 `identity_tone_leaves_every_stage_1_output_alone`; `golden.rs`.
7. **Preview and export disagree**: the same pixel with tone set comes out exactly the same through a display tile and through export *(A13)*. → Task 8 `screen_and_export_agree_with_tone_set`.
8. **A toned greyscale scan, and a colour scan turned black-and-white**: the toned grey becomes RGB everywhere; the black-and-white colour scan becomes one channel and can be written grey *(A2)*. → Task 8 `toned_grey_scan_becomes_rgb_everywhere`, `bw_colour_scan_is_one_channel_and_can_be_written_grey`.
9. **Arrow keys in the curve editor** never step to the next photo *(B3)*. → Task 13 `arrow_in_curve_editor_does_not_change_photo`.
10. **Eyedroppers on pure black, pure white, out-of-range or clashing values**: they always give a valid document *(R-C5)*. → Task 12 `eyedroppers_at_the_extremes_stay_valid`.
11. **A preset file that is not one** (empty, 10 MB, wrong JSON, unknown group, a newer format, a link, a folder): listed as unusable, never applied, never a crash. → Task 18 `bad_preset_files_are_refused`.
12. **The thumbnail cache trim near anything that is not its own**: links, the folder itself a link, other names, a relative path. Nothing outside is touched *(R-C9)*. → Task 19 `cache_trim_never_leaves_its_folder`.

## First milestone: Levels from end to end

Design 8 says Levels is built first and gets the most attention. Tasks 1 to 12 deliver it end to end, on both machines, before Curves starts:

- the stage 1 conditions are closed (Tasks 1 and 2);
- the tone stage exists in the engine, with every step's maths, and stage 1's outputs are unchanged (Tasks 3 to 8);
- redraw speed is measured on the real drag path, and made fast enough, **before** any panel is built, so the panels are built on their final timing (Task 9);
- the histogram, drag-as-one-undo-step, the Levels panel, eyedroppers and the clipping overlay work in the app (Tasks 10 to 12).

**Milestone check (end of Task 12):** on both machines, Ste:
1. opens an 8-bit scan;
2. uses Levels with the histogram, dragging the sliders;
3. uses the eyedroppers and the clipping overlay;
4. undoes a drag in one step;
5. exports, and reopens.

Billy reads the redraw rate during a drag with `--debug`. Ste then applies the same Levels numbers in Photoshop and in the app to the same scan, and compares (call C6). Problems found here are fixed before Task 13.

## File Structure

```
crates/pe-engine/src/
  bounded.rs        the bounded list reader, moved here from pe-sidecar (R-C3)
  tone/
    mod.rs          Tone (the settings), validate, make_valid, is_identity, output_channels
    encode.rs       the perceptual encoding and its fast tables
    balance.rs      temperature and tint as channel gains
    levels.rs       one Levels channel as a function
    curve.rs        a curve: natural cubic spline; its bounded Deserialize
    colour.rs       saturation and vibrance, black-and-white mix, toning
    stage.rs        ToneStage: compiled for one scan; apply, trace; the slow reference
  histogram.rs      Histogram, and Renderer::histogram
  render.rs         (modified) tone in display tiles and the preview; samples; clipping overlay
  export.rs         (modified) tone in written rows; channels and profile after tone; S2-F1..F3; destination_now
  install.rs        (modified) S2-F2: whether the copy made its file
  source.rs         (modified) DestinationNow, public
  doc.rs            (modified) EditDoc.tone; EditDoc drops Eq (FilmSetup keeps it, R-C15)
crates/pe-color/src/fast_display.rs   (only if Task 9 needs it)
crates/pe-sidecar/src/{format.rs,migrate.rs,store.rs}   (modified) format 3; the 2 → 3 arm; tone checks
crates/pe-sidecar/tests/data/format2_stage1.pedit       (new) written by the stage 1 code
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
  drag.rs           drag tokens
  before_after.rs   hold-to-compare and the split view
  worker.rs         (modified) tile streams; generation pacing; histogram, sample, preset and destination jobs; failed tiles
  session.rs, photo_state.rs   (modified) drag tokens; settings actions; previous photo's tone; export re-ask
  view/viewer.rs, view/transform.rs, view/gpu_tiles.rs   (modified) generation(), fit_level(), image_at; overlay; streams
  app.rs, shortcuts.rs, debug.rs   (modified) panel order; shortcuts; strip keys; edits drawn per second
  export/window.rs  (modified) destination checks on the worker; channels after tone
  strip/thumbs.rs   (modified) the cache trim
crates/pe-engine/tests/
  tone.rs           engine tone tests
  golden/           two new tone golden files (stage 1's three untouched)
docs/superpowers/plans/2026-11-14-stage-2-handover.md (+ -PLAIN.md)   started in Task 1
```

The stage 1 handover is kept until Ste says it can go.

---

### Task 1: Carried conditions in export (S2-F1, S2-F2, S2-F3)

The stage 1 sign-off's conditions for export, each with the reviewer's completion check as a named test.

**Files:**
- Modify: `crates/pe-engine/src/{export.rs,install.rs,error.rs,source.rs,lib.rs}`, `crates/pe-app/src/{session.rs,worker.rs,app.rs,export/window.rs}`
- Test: inline in `install.rs`; `crates/pe-engine/tests/export.rs`; `crates/pe-app/tests/exporting.rs`
- Create: `docs/superpowers/plans/2026-11-14-stage-2-handover.md` and `-PLAIN.md`

**Interfaces:**
```rust
// pe-engine (public)
#[derive(Clone, Debug, PartialEq)]
pub enum DestinationNow {
    Absent,
    /// A file whose identity and modified time are known.
    Present(SourceStamp),
    /// Something there that can't be replaced safely: a folder, a broken link,
    /// a file whose identity or time the system won't give, or the scan itself.
    Unusable(String),
}
/// What is at `dest` now, by the export's own rules (`symlink_metadata`,
/// stamp, the scan's identity). On the worker. (R-C6)
pub fn destination_now(dest: &Path, scan: &Scan) -> DestinationNow;
/// Whether a free `.replaced` name is left for `dest` (S2-F3, checked before exporting; R-C18).
pub fn can_keep_old(dest: &Path) -> bool;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination { Absent, Confirmed(SourceStamp) }
// export(.., dest, expected: Destination, ..), and export_hooked likewise
pub enum EngineError { ..,
    ConfirmAgain(PathBuf),     // S2-F1
    LeftIncomplete(PathBuf),   // S2-F2
    TooManyKept(PathBuf),      // S2-F3
}
pub struct ExportHooks<'a> { .., #[doc(hidden)] pub force_copy_failing_read: bool }   // R-C7
// pe-app
pub enum Job { .., CheckDestination { photo: PhotoId, folder: PathBuf, dest: PathBuf, token: u64 } }   // also makes the folder, and checks the path isn't the scan
pub enum Done { .., DestinationChecked { photo: PhotoId, token: u64, result: Result<DestinationNow, String>, room_to_keep: bool } }
pub enum Done { .., Exported { .., result: Result<(), ExportFailure> } }
pub enum ExportFailure { ConfirmAgain(PathBuf), Other(String) }   // typed, not flattened (B6)
pub struct ExportRequest { .., pub expected: Destination }
```

**S2-F1, confirmation.** The export window sends `CheckDestination` instead of doing any file work itself. That moves `create_dir_all`, the scan comparison and `dest.exists()` off the UI thread.
- `Absent`: export at once with `Destination::Absent`.
- `Present(stamp)`: ask "Replace …?" and export with `Confirmed(stamp)`. If `room_to_keep` is false, say so instead (S2-F3).
- `Unusable(why)`: show why, and don't export.

In the engine, the start check compares. `Absent` with something now there, or `Confirmed(s)` with a file that isn't `s`, gives `ConfirmAgain` before anything is written. The commit keeps the stamp read at start, as now.

The window closes when Export is pressed, so the **session** keeps the `ExportRequest` that met `ConfirmAgain`. It shows "{name} changed since you chose to replace it. Replace it now?" in the top-bar export status, with *Replace* and *Cancel* *(B6)*. *Replace* runs a fresh `CheckDestination`:
- if the name is now free, it exports without asking;
- if a file is there, it re-exports the same request (same document snapshot) with that file's stamp;
- if it is unusable, it shows why.

**S2-F2, failed copy.** `copy_into_new` reports whether it made its file. `TempFile::commit` turns that into `LeftIncomplete(dest)`. The message depends on whether the file could be emptied:
- emptied: "Couldn't finish saving {name}: an empty file was left with that name. Delete it, or export under a new name.";
- not emptied: "…an incomplete file was left…".

Cleanup stays through the handle; nothing is deleted by name.

**S2-F3, out of names.** `set_aside` returns `TooManyKept(dest)` when `.replaced` and `.replaced.2` to `.replaced.1000` are all taken: "There are already 1,000 kept copies of {name} (files ending .replaced). Delete some, or export under a new name." `can_keep_old` lets the window say so before exporting. No existing `.replaced` file is ever overwritten.

- [ ] **Step 1:** Write the failing tests:
  - `confirmed_replace_refuses_a_file_changed_while_waiting` (the reviewer's check): confirm Replace on `old.tif`; before the job starts, replace it with a different file → `ConfirmAgain`; both files intact; no leftovers.
  - `the_same_file_changed_in_place_while_waiting_is_asked_again` (new modified time).
  - `absent_destination_refuses_a_file_that_appeared`.
  - `destination_now_names_folders_broken_links_and_the_scan_unusable` (R-C6: a folder, a dangling link, and the scan through a hard link).
  - In `install.rs` (inline, since the function is private; R-C7): `a_failed_copy_says_whether_it_made_its_file` (`#[cfg(unix)]`: copying from a folder fails after the new file is made).
  - In `tests/export.rs`: `a_failed_copy_names_what_it_left`, using `force_copy_failing_read` → `LeftIncomplete`, the file at the name empty or absent, the scan intact.
  - `kept_copies_are_never_overwritten_and_running_out_says_so` (the reviewer's check): with all 1,000 `.replaced` names taken, Replace → `TooManyKept`; every existing file unchanged; `can_keep_old` false.
  - In `pe-app`: `export_window_does_no_file_work_on_the_ui_thread` (a `CheckDestination` is sent); `confirm_again_asks_in_the_top_bar_and_rechecks`; `confirm_again_on_a_freed_name_exports_without_asking`; `a_destination_reply_for_another_photo_is_ignored`.
- [ ] **Step 2:** Run `cargo test -p pe-engine` and `cargo test -p pe-app --test exporting` → FAIL.
- [ ] **Step 3:** Implement. Start the stage 2 handover (what to run on the PC, decisions, open items, the named UI-thread exceptions), with its PLAIN companion.
- [ ] **Step 4:** Run → PASS; the four gates. On a throwaway exFAT disk image, run `a_failed_copy_leaves_its_own_file_empty` (`PE_SMALL_DISK`) and record the message (the reviewer's own completion check). Commit: `fix(export): S2-F1 to S2-F3, the stage 1 sign-off conditions`.

---

### Task 2: Display diagnostic and failing tiles (R6-M1's remainder)

**Files:**
- Modify: `crates/pe-app/src/{display_profile.rs,worker.rs,notices.rs,session.rs,view/viewer.rs}`
- Test: inline tests in `worker.rs` and `display_profile.rs`

**Interfaces:**
```rust
pub fn read_display_profile(source: ProfileSource) -> DisplayProfileRead;
pub struct DisplayProfileRead { pub profile: IccProfile, pub fell_back: Option<FallbackReason> }  // None: usable, or none reported
pub enum FallbackReason { Unreadable, CantDrawTiles }
// carried in Done::DisplayProfile and Effect::DisplayProfileRead (B8)
impl DisplayProfileState { pub fn fell_back(&self) -> Option<FallbackReason>; }   // updated on every result, separately from the profile
impl Viewer { pub fn generation(&self) -> u64; }   // the viewer's tile generation (B7)
pub struct TileFailure { pub generation: u64, pub id: TileId, pub message: String }
impl Worker { pub fn tile_failures(&self) -> Vec<TileFailure>; }   // the current tile generation's
```
- "Generation" in this task, and in Tasks 9, 10 and 17, means the viewer's tile generation, not `OpenPhoto.generation` *(B7)*.
- A fallback for `Unreadable` or `CantDrawTiles` shows the badge "Your screen's colour profile can't be used. Showing colours as standard sRGB." The fallback flag is kept apart from the profile and updated on every result, so the badge clears when a usable profile is read, even one with the same hash as sRGB *(B8)*. A system with no profile shows nothing, as now.
- The worker records a failed tile with its generation, and `want_tiles` does not start it again in that generation. A new generation tries it again. While any tile of the current generation has failed, the top bar shows "Part of the picture couldn't be drawn: {message}".

- [ ] **Step 1:** Write tests:
  - `an_unusable_screen_profile_says_so`;
  - `no_reported_profile_says_nothing`;
  - `the_badge_clears_when_srgb_itself_is_read` (B8);
  - in worker.rs, with a test hook that makes one tile id fail: `a_failing_tile_is_not_retried_in_its_generation`, `a_new_generation_tries_it_again` (the reviewer's check: bounded attempts, a visible diagnostic, success after a change) and `the_failure_is_reported`.
- [ ] **Step 2:** Run `cargo test -p pe-app --lib` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS; gates. Commit: `fix(app): screen-profile fallback is shown; failed tiles are not retried until something changes`.

---

### Task 3: Tone settings in the edit document; edits files format 3

**Files:**
- Create: `crates/pe-engine/src/{bounded.rs,tone/mod.rs,tone/curve.rs}` (curve.rs here only for the type and its `Deserialize`; its maths in Task 5)
- Modify: `crates/pe-engine/src/{doc.rs,lib.rs}`, `crates/pe-sidecar/src/{format.rs,migrate.rs,store.rs}`
- Create: `crates/pe-sidecar/tests/data/format2_stage1.pedit`
- Test: `crates/pe-engine/tests/tone.rs` (and a new allocation-watching binary `crates/pe-engine/tests/curve_limits.rs`), `crates/pe-sidecar/tests/{sidecar.rs,list_limits.rs}`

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
    pub in_black: f32, pub in_white: f32,   // perceptual 0..=1; in_white − in_black ≥ 2/255 on the 0–255 grid; default 0, 1
    pub gamma: f32,                          // 0.10..=9.99, default 1
    pub out_black: f32, pub out_white: f32,  // 0..=1 each, either order; default 0, 1
}
#[serde(default)] pub struct Curves { pub on: bool, pub master: Curve, pub red: Curve, pub green: Curve, pub blue: Curve }
pub struct Curve { pub points: Vec<[f32; 2]> }   // perceptual; default [[0,0],[1,1]]; Deserialize through `bounded`
pub const MAX_CURVE_POINTS: usize = 16;   // call C12
#[serde(default)] pub struct Saturation { pub on: bool, pub saturation: f32, pub vibrance: f32 }  // -100..=100, 0
#[serde(default)] pub struct BwMix { pub on: bool, pub red: f32, pub green: f32, pub blue: f32 }  // on: false; -200..=300 each; default 21, 72, 7 (call C4)
#[serde(default)] pub struct Toning { pub on: bool, pub highlights: Tint, pub shadows: Tint, pub split: bool, pub balance: f32 }  // on: false; balance -100..=100
#[serde(default)] pub struct Tint { pub hue: f32, pub strength: f32 }   // hue 0..360 (sRGB hue, A8), strength 0..=100
impl Tone {
    pub fn validate(&self) -> Result<(), ToneError>;
    /// The nearest valid tone (A1, R-C5): non-finite → default; clamp; Levels
    /// in_black at least 2/255 below in_white; curve points sorted, at least
    /// 1/255 apart (a point too close to its neighbour is dropped, never the
    /// end points), at most 16.
    pub fn make_valid(&mut self);
}
impl Curve { pub fn identity() -> Self; pub fn is_identity(&self) -> bool; }
// pe-engine/src/bounded.rs (moved from pe-sidecar/format.rs, R-C3)
pub fn bounded<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D, max: usize) -> Result<Vec<T>, D::Error>;
pub struct EditDoc { pub film: FilmSetup, pub input_profile: InputProfileChoice, pub geometry: Geometry, pub tone: Tone }  // drops Eq
```

**Rules:**
- `EditDoc` drops `Eq` (floats). `FilmSetup` and `Geometry` keep it, since they have no floats *(R-C15)*. Nothing needs `Eq` on `EditDoc`: `History` and `PhotoState::edit` use `PartialEq`. Confirm with `cargo check`.
- **Validation** compares spacing and gaps on the 0–255 grid: `((x1 − x0) * 255).round() >= 1`, and the same for Levels' 2/255 gap. Never as exact float differences *(A1)*.
- **Bounded reading.** `bounded` moves to pe-engine as a public helper. pe-sidecar's lists and the new `Curve` deserialiser both use it, and so do presets (Task 18). The 64-point limit is therefore enforced while the list is read *(R-C3)*.
- **Validation on read.** `Tone::validate` checks every range and that every number is finite. `Sidecar::validate` calls it for every version; a failure is `Corrupt`.
- **Format 3.** `FORMAT_VERSION` becomes 3. `migrate::read_older` gains an explicit `2 =>` arm *(R-C2)*. It reads through `Sidecar`'s own `Deserialize` (keeping the profile-table checks and bounded lists), then sets `format_version = 3`. Format 2 has no tone, so tone is the default. Format 1 migrates as now.
- **Hard-coded 2s.** Update the tests that write `"format_version":2` (`list_limits.rs:76`, `sidecar.rs:1387` and `:1718`). `list_limits` runs for both 2 and 3.
- **`PhotoState::edit`** calls `make_valid` on the new document before comparing and committing *(R-C5)*. A NaN can therefore never make every edit look like a change.

- [ ] **Step 1:** Make the fixture:
  1. In a temporary worktree at `1266056` (the stage 1 merge), write a format 2 edits file with two versions, a turn and a custom input profile, using the stage 1 code (the recipe used for `format1_custom_profile.pedit`). Copy it to `tests/data/format2_stage1.pedit`.
  2. **In the same worktree, after Step 4 below**, copy in a format 3 file written by the new code. Run the stage 1 sidecar code against it, and record that it is refused as too new and the photo opens read-only (`photo_state.rs:426`) in the handover *(R-C13)*.
  3. Remove the worktree.
- [ ] **Step 2:** Write tests:
  - `tone.rs`: `default_tone_is_valid_and_identity`; `tone_serde_roundtrip`; `tone_values_out_of_range_are_invalid` (one case per range, plus `NaN` and infinity for each float); `every_point_spacing_the_editor_can_make_is_valid` (every n/255 neighbour pair, and every arrow nudge from every n/255, A1); `every_levels_gap_the_panel_allows_is_valid`; `make_valid_always_gives_a_valid_tone` (a sweep of broken tones: NaN, infinities, reversed Levels, 200 points, duplicate x).
  - `curve_limits.rs` (its own binary; watches allocations only during `serde_json::from_str::<Curve>` of a string built beforehand; R-C4): `long_curves_are_refused_while_read` (100,000 and 2,000,000 points → `Err`, largest allocation under 4 KiB).
  - `sidecar.rs`:
    - `a_format_2_file_written_by_the_stage_1_code_opens_and_saves_as_format_3` (versions, turns and profile unchanged; tone default; the saved file says 3; its `.bak` too);
    - `format_4_is_too_new`;
    - `tone_values_out_of_range_make_the_file_corrupt`;
    - `long_curve_lists_make_the_file_corrupt`.
  - `list_limits.rs`: run for formats 2 and 3.
- [ ] **Step 3:** Run `cargo test -p pe-engine --test tone --test curve_limits`, `cargo test -p pe-sidecar` → FAIL.
- [ ] **Step 4:** Implement. **Step 5:** Run → PASS; gates; Step 1's second part. Commit: `feat(engine): tone settings in the edit document; edits files are format 3`.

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
/// Tables for the hot path: `encode` over linear 0..=1 and `decode` over
/// perceptual 0..=1, linearly interpolated; outside 0..=1, the exact functions.
pub struct Encoding { .. }
impl Encoding { pub fn get() -> &'static Encoding; pub fn encode(&self, x: f32) -> f32; pub fn decode(&self, v: f32) -> f32; }
```
The tables' sizes are whatever passes the tests below (start at 65,537 for `encode` and 4,097 for `decode`); the sizes used are recorded in the handover.

- [ ] **Step 1:** Write tests:
  - `encode_matches_srgb_at_known_points`: 0, 0.0031308, 0.18, 0.5 and 1 against their published values.
  - `decode_inverts_encode`: a sweep of 100,000 points over −0.5..=2, round trip within 1e-6 absolute below 1e-3 and 1e-6 relative above *(A14)*.
  - `tables_match_the_functions`: 1,000,000 points over 0..=1, plus 10,000 over linear 0..=1e-3; the tables within half a 16-bit step (7.6e-6) of the exact functions.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(engine): perceptual encoding for tone tools`.

---

### Task 5: Per-channel tone: colour balance, Levels, curves

**Files:**
- Create: `crates/pe-engine/src/tone/{balance.rs,levels.rs}`; modify `tone/curve.rs`
- Test: inline

**Interfaces:**
```rust
/// Linear gains for R, G, B (call C7): temperature t gives red 2^(t/200) and
/// blue 2^(−t/200); tint m gives green 2^(−m/200). The three are then divided
/// by the working-space luminance of (gain_r, gain_g, gain_b), so a neutral
/// grey keeps its brightness.
pub fn balance_gains(b: &Balance) -> [f32; 3];
/// One Levels channel on a perceptual value: clamp((v − in_black) / max(in_white − in_black, 1/255), 0, 1)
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
  - Levels:
    - `identity_levels_is_identity_within_0_to_1`;
    - `levels_known_values` (in 0.2–0.8 at gamma 1: 0.5 → 0.5, 0.2 → 0, 0.8 → 1; at gamma 2: 0.5 → 0.5^(1/2));
    - `levels_edges` (gamma 0.10 and 9.99; in_black equal to in_white gives no division by zero, A14; output black above output white inverts; values outside the input range clip).
  - Curve:
    - `identity_curve_is_identity`; `the_spline_passes_through_every_point`; `flat_beyond_the_end_points`;
    - `s_curve_is_symmetric_and_monotone` (points (0,0), (0.25,0.15), (0.75,0.85), (1,1));
    - `close_steep_points_overshoot_then_clamp` (points (0,0), (0.2,0), (0.25,0.5), (1,1): the unclamped spline leaves 0..1, the result stays in it; A14);
    - `sixteen_points_evaluate`.
- [ ] **Step 2:** Run `cargo test -p pe-engine tone::` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(engine): colour balance, Levels and curves maths`.

---

### Task 6: Cross-channel tone: saturation and vibrance, black-and-white, toning

**Files:**
- Create: `crates/pe-engine/src/tone/colour.rs`
- Test: inline

**Definitions (A6–A9):**
- **Luminance.** `Y` is the working space's true linear luminance, `0.2880 R + 0.7119 G + 0.0001 B` (the Y row of the ROMM matrix) on **linear** values. `L = encode(Y)`. The weights are never applied to encoded values *(A6)*.
- **Hue.** Hue is measured in **sRGB**: linear working values go through the fixed ROMM-to-linear-sRGB matrix, are encoded with the sRGB curve, and HSV hue is taken from that. Preset hues and the skin range therefore read as ordinary sRGB hues, and the panels' hue swatches are drawn through the same maths *(A8)*.
- **Saturation** s (−100..=100), on perceptual values: `c' = L + (c − L)(1 + s/100)`. Then each pixel is rescaled in linear light so its `Y` is unchanged. So −100 gives the true grey *(A6)*.
- **Vibrance** v: the same, with the amount scaled by `clamp(1 − sat, 0, 1)`, where `sat` is the pixel's (max − min) in perceptual terms *(A14)*. It is multiplied by the skin factor: 0.5 for hues 20° to 40° (sRGB), rising smoothly (smoothstep) to 1 over the 10° either side.
- **Black-and-white mix** (call C4): the linear working values go through the same ROMM-to-linear-Rec.709 matrix. Then `Y' = (r·red + g·green + b·blue) / 100` on those primaries, one channel, linear *(A9)*.
- **Toning** of a grey `Y` (linear):
  - **Hue direction.** The tint direction `d` is the sRGB-hue colour at full saturation and value, converted to linear working RGB, minus its own `Y`, scaled so that `|d| = 1`. So adding it changes no luminance to first order.
  - **Strength.** The pixel is `Y·(1,1,1) + k·d`, with `k = strength/100 × 0.25 × 4·L·(1 − L) × Y`: strongest in the mid-tones, nothing at black or white.
  - **Exact luminance.** The result is rescaled in linear light so its `Y` is exactly the input `Y`.
  - **Split toning.** The shadows tint and the highlights tint are crossfaded by `smoothstep(b − 0.1, b + 0.1, L)`, where `b = 0.5 + balance/200`. There is no hard step *(A7)*.

**Interfaces:**
```rust
pub fn luminance(linear: [f32; 3]) -> f32;
pub fn srgb_hue(linear: [f32; 3]) -> Option<f32>;   // None for a neutral
pub fn saturate(px: [f32; 3], s: &Saturation) -> [f32; 3];   // linear in, linear out
pub fn bw_mix(px: [f32; 3], m: &BwMix) -> f32;              // linear in, one linear channel out
pub fn tone_grey(y: f32, t: &Toning) -> [f32; 3];            // linear grey in, linear RGB out, Y kept
```
- [ ] **Step 1:** Write tests:
  - Saturation and vibrance:
    - `zero_saturation_is_identity`;
    - `minus_100_saturation_is_the_true_grey` (equals `Y` within 1e-5);
    - `saturation_keeps_luminance`;
    - `vibrance_moves_muted_more_than_saturated`;
    - `vibrance_spares_skin` (an sRGB skin pixel moves at most half as far as an sRGB blue one of the same saturation);
    - `vibrance_factor_never_negative`.
  - Black-and-white mix:
    - `neutral_mix_of_a_neutral_grey_keeps_it` (every preset in call C4 sums to 100);
    - `red_filter_darkens_an_srgb_sky_by_at_least_a_stop` (sRGB 90, 140, 215, against Neutral; A9).
  - Toning:
    - `toning_keeps_linear_luminance` (within 1e-5);
    - `toning_strength_zero_is_grey`;
    - `split_toning_crosses_smoothly` (no step between neighbouring L values);
    - `preset_hues_read_as_srgb`.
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
    /// Nothing to do. A group counts as nothing when it is off or neutral.
    /// On `gray` scans the colour-only groups (balance, saturation, the
    /// black-and-white mix) and the R, G, B channels of Levels and Curves
    /// are ignored (A5). On colour scans toning counts only when `bw.on` (B9).
    pub fn is_identity(&self, gray: bool) -> bool;
    /// After tone, by the same rules as `is_identity`:
    /// grey scan: 3 if toning counts, else 1.
    /// colour scan: 1 if black-and-white is on and toning doesn't count (A2), else 3.
    pub fn output_channels(&self, scan_channels: u8) -> u8;
}
pub struct ToneStage { .. }
impl ToneStage {
    /// `None` when `tone.is_identity(..)`: callers then skip tone entirely.
    pub fn new(tone: &Tone, scan_channels: u8) -> Option<Arc<ToneStage>>;
    pub fn in_channels(&self) -> u8;  pub fn out_channels(&self) -> u8;
    /// `src`: n pixels of linear working data; `dst`: n pixels of `out_channels`, linear.
    pub fn apply(&self, src: &[f32], dst: &mut [f32]);
    /// One pixel's perceptual values at Levels' input, at Curves' input and at the end (for eyedroppers, the curve marker and the histogram).
    pub fn trace(&self, px: &[f32]) -> ToneTrace;
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneTrace { pub levels_in: [f32; 3], pub curves_in: [f32; 3], pub out: [f32; 3] }
/// The slow, exact order of design 4.2 [C], pixel by pixel, with no tables. For tests.
#[doc(hidden)] pub fn reference_tone(tone: &Tone, scan_channels: u8, px: &[f32]) -> Vec<f32>;
```

**Order** (design 4.2 [C]; call C6 for Levels and Curves). A group that doesn't count is left out:
1. balance gains (linear);
2. `Encoding::encode`, unbounded;
3. if Levels or Curves count: the per-channel **perceptual** table (each channel's own Levels then master, then own Curves then master), with its input clamped to 0..=1 (both tools clip there);
4. saturation and vibrance;
5. decode;
6. black-and-white mix (to one channel);
7. toning (to three).

**The table is indexed by the perceptual value** *(A3, R-C10)*: 4,097 entries, linear interpolation.
- With no Levels and no Curves, there is no table, and balance runs unclipped *(A5)*.
- Grey scans use the master table only.
- **Accuracy:** within half a 16-bit step (in perceptual terms) of `reference_tone` everywhere except within one table step of a Levels input black point at gamma above 1. There the bound is one 8-bit step, and the measured worst case is recorded in the handover. If that is not met, the table grows.
- The stage is built once per tone change, under the renderer's lock *(A11)*. Its build time is measured in Task 9.

- [ ] **Step 1:** Write tests:
  - `identity_has_no_stage`: the default `Tone`; every group switched off with values set; a grey scan with only R/G/B channel edits; a colour scan with toning on and B&W off.
  - `stage_matches_the_reference`. Inputs: for ten fixed `Tone`s covering every group alone and all together, a 64³ grid over 0..=1.2, plus dense points at linear 0..=1e-3, at negative values, at each Levels `in_black ± k·step` (k = 0..4) and `in_white`, and at gamma 9.99 *(A3)*. Expected: within the tolerances above.
  - `grey_scan_ignores_colour_groups`.
  - `toning_a_grey_scan_gives_three_channels`.
  - `bw_on_a_colour_scan_gives_one_channel`.
  - `toning_on_a_colour_scan_needs_bw` (B9).
  - `trace_points_at_each_tool`.
  - `balance_alone_does_not_clip` (inputs above 1 and below 0 come through).
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(engine): the tone stage, compiled per scan`.

---

### Task 8: Tone in the screen, export and preview

**Files:**
- Modify: `crates/pe-engine/src/{render.rs,export.rs}`, `crates/pe-engine/tests/golden.rs`, `crates/pe-app/src/{session.rs,export/window.rs}` *(A2)*
- Test: `crates/pe-engine/tests/{render.rs,export.rs,golden.rs,samples.rs}`; two new golden files

**Changes:**
- **The tone stage cache.** `Renderer` keeps the last two `(Tone, channels) → Arc<ToneStage>` (two, for before and after; B2). A new one is built only when tone changes.
- **Display tiles.** `display_tile`: after gathering each working row, `stage.apply` into a row of `out_channels`. `display_transform` is keyed by **(display profile hash, source channels)**. A one-channel black-and-white result therefore goes through `GrayToRgb` and keeps `make_neutrals_exact` *(A2)*.
- **Export.** `write_pixels` applies the stage **inside the parallel band map, right after `working_rows`** (export.rs, the band closure), so tone comes before the Resizer, in design order and in parallel *(A10)*. The channel count after tone sets the Resizer's channels, `row_len`, `Rows.resized` and the `FromWorking` source layout.
- **One channel count everywhere.** `resolve_export(spec, w, h, channels)` is always given `Tone::output_channels`. That covers the engine and the app's callers: `session.rs` (the check before queueing) and `export/window.rs` (the size line and the Export button) *(A2)*.
- **Output profile.** `resolve_output_profile`:
  - **Source** for a toned grey scan is Adobe RGB (call C3).
  - A black-and-white colour photo (one channel) may be written in Gray Gamma 2.2.
  - A toned photo (three channels) in a greyscale profile is refused: "A toned photo needs a colour profile. Choose sRGB, Adobe RGB or another colour one." (call C15).
  - The stage 1 error "a colour scan can't be written in a greyscale profile yet" stays only for a colour photo with black-and-white off.
- **Preview.** `render_preview` applies the stage, so the strip shows the edited look.
- **Golden files** *(R-C1)*. `golden.rs`'s `check()` writes only when the case's file is named in `PE_REGEN_GOLDEN` (comma-separated). It refuses to overwrite an existing file unless that file is named. The header comment shows the new usage.

- [ ] **Step 1:** Write the identity test **before changing any code in this task**: `identity_tone_leaves_every_stage_1_output_alone`.
  - It holds BLAKE3 hashes of the display tiles (sRGB and Display P3, each level), the 16-bit and 8-bit exports and the preview of the three stage 1 golden documents, computed by the code as it is.
  - **Per OS** *(R-C12)*: the Mac's hashes are recorded now. The Windows hashes are recorded on the PC from the same unchanged code, at the commit before this task's changes, and committed under `#[cfg(windows)]`.
  - It passes then. It must still pass after the change, with `tone: Tone::default()` and with every tone group switched off.
  - Display tiles are re-baselined only by Task 9's fast path, if built.
- [ ] **Step 2:** Write the other tests:
  - `screen_and_export_agree_with_tone_set`: with a non-trivial `Tone`, a level-0 display tile in sRGB and an sRGB 8-bit export at Original size are **exactly** equal pixel for pixel. Both use the same transform and position-keyed dither *(A13)*.
  - `toned_grey_scan_becomes_rgb_everywhere`: the display tile is colour; the TIFF export is RGB in Adobe RGB under **Source**; the JPEG export is RGB; the preview is colour.
  - `bw_colour_scan_is_one_channel_and_can_be_written_grey`: Gray Gamma 2.2 gives a one-channel TIFF; sRGB gives exact neutrals (R = G = B in every pixel).
  - `toned_photo_in_a_grey_profile_is_refused`.
  - `preview_shows_the_edited_look`.
  - Golden: two new documents, `tone_colour` (balance, Levels, Curves and saturation on the 8-bit sRGB fixture) and `tone_bw_toned` (black-and-white and split toning on the 16-bit fixture). Written once on the Mac with `PE_REGEN_GOLDEN=tone_colour.tif,tone_bw_toned.tif`.
  - `regenerating_one_golden_never_touches_the_others` (R-C1).
  - `samples.rs`: each sample also exports with a fixed non-trivial `Tone`, reads back, and is left byte for byte unchanged.
  - In `pe-app`: `export_window_uses_the_channels_after_tone` (a black-and-white colour photo can choose Gray Gamma 2.2).
- [ ] **Step 3:** Run → FAIL. **Step 4:** Implement. **Step 5:** Run → PASS, including `cargo test --release -p pe-engine --test golden --test samples` with samples. Then `git diff --exit-code` on the three stage 1 golden files. Commit: `feat(engine): tone on screen, in export and in the preview`.

---

### Task 9: Redraw on the real drag path (before any panel)

Design 13: a tone slider drag at fit view must show at least 15 updates a second on the laptop (30 on the Mac).

**The measured risk.** Stage 1 found Little CMS's float transform to be half of an export's time. `display_tile` makes the same call for every row: about 115 ms for a fit view on the laptop by stage 1's figures, so about 9 a second **before** any tone work *(A4)*.

**The structural risk** *(B1)*:
- Each drag step makes a new document, and so a new viewer generation (viewer.rs).
- `want_tiles` drops finished tiles of an older generation (worker.rs), and `render_tile` drops a tile whose generation has moved on.
- Slider events come at about 60 a second, so the screen keeps the pre-drag image until the mouse stops.

This task fixes the structure, measures, and builds the fast path if needed.

**Files:**
- Modify: `crates/pe-app/src/{view/viewer.rs,worker.rs,debug.rs}`; create `crates/pe-engine/examples/redraw_bench.rs`
- Possibly create: `crates/pe-color/src/fast_display.rs`
- Test: inline in `viewer.rs` and `worker.rs`

**Generation pacing** *(B1)*. While a tone drag is open, the viewer starts a new generation only when:
- every visible tile of the current generation has arrived; or
- 150 ms have passed since that generation started.

A newer document that comes in meanwhile replaces the one waiting. Tiles from the generation just before the current one are still shown until replaced (the GPU cache's existing fallback). When the drag ends, the latest document is always drawn.

**Edits drawn per second.** A new `--debug` line: the number of generations whose last visible tile arrived, in the last second, during a drag.

**`redraw_bench <scan>`.** Drives the worker and viewer logic headlessly:
- a 1920 × 1080 window at fit;
- 60 tone changes a second for 5 seconds;
- one histogram per drawn generation (Task 10 adds it; until then a stand-in pass over the same tiles), and the stage build for every change *(A11)*.

It prints the edits drawn per second, the median time per full redraw, and the stage build time.

**`FastDisplay`** (only if needed; A4, R-C17). For matrix-and-curve display profiles only (most screens: sRGB, Display P3, typical calibrated profiles). It is a 3 × 3 matrix from linear ProPhoto to the display's linear RGB, then the display's inverse curve from a table. It returns `None`:
- for any other kind of profile;
- for a profile whose black point is not zero (black-point compensation is then not a no-op);
- for sampled `curv` curves it can't invert exactly.

On building, it checks itself against `FromWorking` on a probe grid that includes values below 0 and above 1, and returns `None` if any probe is more than half an 8-bit step out. Exports and previews never use it.

- [ ] **Step 1:** Write `generations_faster_than_tiles_still_reach_the_screen`: documents change every 16 ms while each tile takes 30 ms; within one second, at least three generations are fully drawn and shown. Run → FAIL. Implement the pacing → PASS.
- [ ] **Step 2:** Add the readout and the bench. Run on the Mac with `35mm-colour/Lots.tif`, `120-colour/BAD.tif` and the strip; record in the results file. Also time a toned export of `BAD.tif` *(A10)*.
- [ ] **Step 3:** On the PC: the same, plus the toned export of the made-up 120 HDRi file (stage 1's tightest: about 21–24 s against 30). Record.
- [ ] **Step 4:** If the laptop is at or above 15 a second (the Mac at 30), record and stop. Otherwise, the fast path:
  1. Write `fast_display_matches_lcms`: sRGB, Display P3 and a calibrator-style profile (a matrix with a non-standard white and 1024-entry sampled curves). A 64³ grid over −0.1..=1.2 must come within half an 8-bit step of `FromWorking`. Also `fast_display_refuses_what_it_cannot_match` (a non-zero black point; a LUT profile). Run → FAIL.
  2. Implement, and use it in `display_tile` when available → PASS.
  3. **Re-baseline the display-tile hashes** of the identity test in their own commit, `test: display tiles re-baselined for the fast display path`, and say why. The export and preview hashes don't change.
  4. Bench again on both machines.
  5. If still short, a coarser pyramid level is shown during the drag (the stage 1 viewer already falls back to coarser tiles; this asks for them first). Measure again.
  6. If still short, stop and report the figures to Ste before building panels.
- [ ] **Step 5:** Gates. Commit: `perf: tone drags redraw while dragging` (and `feat(color): fast display path` if built).

---

### Task 10: The histogram

**Files:**
- Create: `crates/pe-engine/src/histogram.rs`
- Modify: `crates/pe-app/src/{worker.rs,view/viewer.rs}`
- Test: `crates/pe-engine/tests/render.rs`; inline worker tests

**Interfaces:**
```rust
#[derive(Clone, Debug, PartialEq)]
pub struct Histogram {
    /// 256 bins over perceptual 0..=1 of the final image (call C10).
    pub red: [u32; 256], pub green: [u32; 256], pub blue: [u32; 256], pub luma: [u32; 256],
    pub pixels: u64,
    /// Pixels with any channel at or below 0, or at or above 1, with a
    /// margin of half a 16-bit step (A12).
    pub clipped_shadows: u64, pub clipped_highlights: u64,
}
impl Renderer { pub fn histogram(&self, doc: &EditDoc, level: u8) -> Result<Histogram, EngineError>; }
impl Viewer { pub fn fit_level(&self) -> u8; }   // the level used at fit for the current window (B7)
pub enum Job { .., Histogram { photo: PhotoId, version: usize, doc: Arc<EditDoc>, renderer: Weak<Renderer>, level: u8 } }
pub enum Done { .., Histogram { photo: PhotoId, version: usize, doc: Arc<EditDoc>, histogram: Histogram } }
```
- **Where it's computed.** From the fit-view level (design 8). It reads cached working tiles, so after the first draw it costs only the tone stage and the counting.
- **Grey scans.** The four sets of bins are the same, unless the scan is toned *(A14)*. "Inside the crop" means the whole image until crop arrives in stage 7.
- **When it runs.** The histogram is keyed by document and fit level, not by viewer generation, so zooming doesn't redo it *(B7)*. It runs after the visible tiles of its document have arrived, so it never slows the redraw (A11). At most one runs at a time; a newer request replaces a waiting one. A result whose photo, version or document is no longer current is dropped.
- **Clipping.** Judged in the working space after tone (what Levels and Curves see), not in the output profile. A colour that clips only when written to sRGB is not counted (call C9).

- [ ] **Step 1:** Write tests:
  - `histogram_counts_every_pixel_once`;
  - `histogram_of_known_values` (a generated scan with three known colours: the bins land where `encode` says);
  - `histogram_follows_tone` (Levels input white 0.5: everything at or above 0.5 lands in bin 255 and counts as clipped highlights);
  - `white_and_black_count_as_clipped_steadily` (sRGB 255 and 0 through the profile; A12);
  - `histogram_of_a_tiny_scan` (1 × 1 and 1 × 600);
  - `only_the_latest_histogram_is_made`;
  - `zooming_does_not_redo_the_histogram`;
  - `a_histogram_for_another_photo_is_dropped`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement; add it to the bench (Task 9). **Step 4:** Run → PASS. Commit: `feat: histogram of the final image`.

---

### Task 11: Drag as one undo step; the right-hand panel; Levels and the histogram on screen

**Files:**
- Create: `crates/pe-app/src/{drag.rs,panels/tool_panel.rs,panels/histogram.rs,panels/levels.rs}`
- Modify: `crates/pe-app/src/{session.rs,photo_state.rs,app.rs}`
- Test: `crates/pe-app/tests/persistence.rs` (drag tests); inline tests for the panels' pure parts

**Interfaces:**
```rust
/// Fixed at mouse-down (B4, R-C11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragToken { pub photo: PhotoId, pub version: usize, pub id: u64 }
pub enum Action { ..,
    StartDrag(DragToken),
    /// One step of a drag: these collapse into one undo step until `EndDrag`.
    EditDrag { token: DragToken, tag: &'static str, edit: Box<dyn FnOnce(&mut EditDoc)> },
    EndDrag(DragToken),
}
impl Session { pub fn drag_token(&mut self) -> Option<DragToken>; }   // for the open photo and version, with a fresh id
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
pub enum LevelsChange { Set { channel: LevelsChannelPick, value: LevelsChannel, dragging: bool }, Pick(LevelsChannelPick), Eyedropper(Eyedropper), ShowClipping(bool) }
pub fn levels_ui(ui: &mut Ui, view: &LevelsView) -> Option<LevelsChange>;
```

**Drag rules** *(B4, R-C11)*:
- The session refuses an `EditDrag` or `EndDrag` whose token isn't the open drag's, or whose photo or version is no longer current.
- `Undo`, `Redo`, switching photo or version, and closing all end the open drag and cancel its token.
- The panel ignores pointer movement until the button is released after that.
- A frame with no mouse button down ends any open drag, so a lost `EndDrag` can't merge two drags.
- `EditDrag` goes through `History::commit_coalesced` and, like `Edit`, through `remember_film` and `make_valid`.
- Autosave stays debounced at 500 ms. A drag usually saves once after it ends; a drag that pauses for more than 500 ms saves at the pause too, which is harmless *(B12, R-C11)*.

**Panel order** down the right side (design 11.1): histogram; **Levels (open)**; Film setup; Colour balance; Curves; Saturation; B&W and toning. Versions stay where they are. All but Levels and the histogram start closed. Colour-only panels are hidden for grey scans (design 4.2).

**Levels panel:**
- **Channels.** A channel picker (Master, Red, Green, Blue; Master only on grey), and the histogram of the picked channel.
- **Input.** Under the histogram, three input handles (black, grey, white) on a 0–255 scale, with gamma shown as 0.10 to 9.99. The grey handle stays between black and white as they move, as in Photoshop.
- **Output.** An output gradient with two handles.
- **Numbers.** Numeric fields for all five values.
- **Buttons.** The three eyedropper buttons (Task 12), and the panel's on/off and reset.
- **Drags.** A handle drag sends `StartDrag`, then `EditDrag` steps, then `EndDrag`.
- **Clipping while dragging.** Alt-dragging the input black or white handle shows the clipping overlay for as long as the drag lasts, as Photoshop does (call C9; B12).

**Histogram widget.** R, G, B overlaid (or one grey) plus luminance, at the top of the panel, with corner buttons for the clipping overlay (Task 12).

- [ ] **Step 1:** Write tests:
  - `a_drag_is_one_undo_step` (30 steps, then `EndDrag`; one `Undo` returns to before);
  - `a_drag_step_after_undo_adds_no_step` (Undo, then a held slider's step: refused; one more Undo still goes back);
  - `a_drag_step_after_a_switch_is_refused` (photo switch and version switch: the new photo or version is untouched);
  - `a_lost_end_drag_does_not_merge_two_drags`;
  - for the Levels panel's pure mapping: `handle_positions_round_trip` and `grey_handle_follows_black_and_white`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS; hand check on the Mac (panel order, Levels dragging with the picture updating during the drag, undo). Commit: `feat(app): Levels and the histogram; a drag is one undo step`.

---

### Task 12: Samples from the image, eyedroppers, the clipping overlay

**Files:**
- Create: `crates/pe-app/src/tools.rs`
- Modify: `crates/pe-engine/src/render.rs`, `crates/pe-app/src/{worker.rs,session.rs,view/viewer.rs,view/transform.rs,panels/levels.rs}`
- Test: `crates/pe-engine/tests/render.rs`; inline tests; `crates/pe-app/tests/persistence.rs`

**Interfaces:**
```rust
impl Renderer {
    /// The average of a (2r+1)² square around (x, y) in output coordinates at `level`, traced through the tone stage.
    pub fn sample(&self, doc: &EditDoc, level: u8, x: u32, y: u32, radius: u32) -> Result<ToneTrace, EngineError>;
    pub fn display_tile_with(&self, doc: &EditDoc, id: TileId, display: &IccProfile, overlay: Overlay) -> Result<DisplayTile, EngineError>;
}
#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct Overlay { pub clipping: bool }
impl ViewTransform { pub fn image_at(&self, screen: [f32; 2]) -> [f32; 2]; }   // public; the inverse of image → screen
pub enum ImageTool { None, Eyedropper { panel: ToolKind, which: Eyedropper }, CurvePoint }   // Eyedropper, ToolKind: Task 11
pub enum SamplePurpose { Eyedropper(ToolKind, Eyedropper), CurveMarker, CurvePoint }
// Every sample carries what it was asked for (B5):
pub enum Job { .., Sample { photo: PhotoId, version: usize, doc: Arc<EditDoc>, renderer: Weak<Renderer>, level: u8, at: [u32; 2], purpose: SamplePurpose } }
pub enum Done { .., Sampled { photo: PhotoId, version: usize, doc: Arc<EditDoc>, purpose: SamplePurpose, trace: ToneTrace } }
pub enum Effect { .., Sampled { purpose: SamplePurpose, trace: ToneTrace } }   // only for a current reply
```
- **Sampling.** Radius 2 at the level on screen (a 5 × 5 average). The UI thread never reads pixels: the viewer turns the pointer into image coordinates and the worker samples.
- **Late replies.** The session drops a reply whose photo, version or document is no longer current. A current reply goes to the app as an `Effect`, and the eyedropper's edit is worked out against the document current **then** *(B5)*.
- **Levels eyedroppers.** These work on the sampled Levels input, per channel R, G and B. Each sampled value is first clamped to 0..=1 *(R-C5)*.
  - **Black** sets each channel's input black to the sample. Where that would come within 2/255 of the input white, it stops 2/255 below it.
  - **White** sets each channel's input white, the same way round.
  - **Grey** sets each channel's gamma so that the sample's value maps to the sample's luminance. When either value is within 1/255 of 0 or 1, it does nothing and says "Pick a mid-tone for the grey point". The gamma is clamped to 0.10..=9.99.
  - On a grey scan, only master black and white are offered.
  - Each click is one undo step, through `make_valid`. Esc or another tool ends the eyedropper.
- **Clipping overlay.** With `Overlay.clipping`, a pixel whose final value has any channel at or above 1 is drawn red, and any channel at or below 0 is drawn blue, using the histogram's margin (call C9; A12). The toggle is part of the tile request, so tiles redraw when it changes.

- [ ] **Step 1:** Write tests:
  - Sampling: `sample_averages_the_square` (known colours); `sample_at_the_edge_uses_what_exists`; `sample_follows_turns`.
  - Eyedroppers: `black_eyedropper_sets_input_blacks`; `white_eyedropper_sets_input_whites`; `grey_eyedropper_neutralises_the_sample` (the traced output has R = G = B within 1e-3); `eyedroppers_at_the_extremes_stay_valid` (samples of 0, 1, above 1, below 0, and black picked above white: the document always validates; R-C5).
  - `stale_sample_is_ignored_after_switch` (B5).
  - `clipping_overlay_marks_only_clipped_pixels` (nothing clipped: the tile is the same as without the overlay; all clipped: every pixel marked).
  - `image_at_inverts_the_transform`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat: eyedroppers, image samples and the clipping overlay`.
- [ ] **Step 5: The milestone check** (above), on both machines, with the results in the results file and the handover. On the PC: the four gates (record the Windows count), `golden` and `samples` in release, and the redraw readings during a drag. Problems found here are fixed before Task 13.

---

### Task 13: The curve editor

**Files:**
- Create: `crates/pe-app/src/panels/curves.rs`
- Modify: `crates/pe-app/src/app.rs` (the strip's keys)
- Test: inline tests of the editor's pure state (`CurveEditor`), separate from drawing; `crates/pe-app/tests/` for the key routing

**Interfaces:**
```rust
pub enum CurveChannel { Master, Red, Green, Blue }
/// The editor's state, kept by the app between frames; drawing is a thin layer over it.
pub struct CurveEditor { pub channel: CurveChannel, pub selected: Option<usize>, drag: Option<Drag> }
pub struct CurveKey { pub key: CurveKeyKind, pub shift: bool }
pub enum CurveKeyKind { Left, Right, Up, Down, Delete, NextPoint, PreviousPoint }   // NextPoint '+', PreviousPoint '−', as Photoshop (B3)
pub enum CurveEdit { SetPoints { channel: CurveChannel, points: Vec<[f32; 2]>, dragging: bool }, EndDrag, ResetChannel(CurveChannel), ResetAll }
impl CurveEditor {
    pub fn press(&mut self, curve: &Curve, at: [f32; 2]) -> Option<CurveEdit>;   // on a point: select; on empty space: add a point on the curve at that x, selected
    pub fn drag_to(&mut self, curve: &Curve, at: [f32; 2]) -> Option<CurveEdit>; // move the selected point, between its neighbours; off the box by more than 0.1: removes it (not an end point)
    pub fn release(&mut self) -> Option<CurveEdit>;
    pub fn key(&mut self, curve: &Curve, key: CurveKey) -> Option<CurveEdit>;   // arrows: 1/255 (Shift: 10/255); Delete/Backspace: remove; + and −: next and previous point
    pub fn set_numbers(&mut self, curve: &Curve, input: u8, output: u8) -> Option<CurveEdit>;  // the fields, on 0..=255
    /// The curve changed from outside (Undo, another channel, another photo): forget the selection (B12).
    pub fn curve_changed(&mut self);
}
```
- **Drawing:**
  - a square plot with quarter grid lines;
  - the picked channel's histogram drawn faintly behind it;
  - the curve from `Curve::eval` (the same spline the engine uses);
  - points as small squares, the selected one filled;
  - the input/output fields for the selected point;
  - the channel picker (Master only on grey), eyedropper buttons, channel reset and whole-tool reset, and a presets menu (Task 18).
- **Drags.** A drag is a `StartDrag`/`EditDrag`/`EndDrag` drag (Task 11), so it is one undo step. Every edit goes through `make_valid`. At most 16 points (call C12): a press that would add the 17th does nothing.
- **Keyboard** *(B3)*. A click in the editor calls `request_focus()`, and the editor keeps focus while a point is selected. The strip's arrow-key stepping already does nothing while a widget has focus (app.rs). `Tab` is left to egui's focus movement.

- [ ] **Step 1:** Write tests:
  - Points: `click_on_empty_space_adds_a_point_on_the_curve`; `click_on_a_point_selects_it`; `a_point_cannot_pass_its_neighbours`; `dragging_off_the_box_removes_it`; `end_points_cannot_be_removed`.
  - Keys and fields: `arrow_keys_nudge` (results always validate); `delete_removes_the_selected_point`; `plus_and_minus_move_the_selection`; `numbers_move_the_point`.
  - Limits and outside changes: `the_seventeenth_point_is_not_added`; `selection_is_forgotten_when_the_curve_changes_outside`.
  - `a_drag_is_one_edit_stream_then_end`.
  - `arrow_in_curve_editor_does_not_change_photo` (B3), including Shift+arrow.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS; hand check on the Mac. Commit: `feat(app): the curve editor`.

---

### Task 14: Curves on the image: drag, live marker, eyedroppers

**Files:**
- Modify: `crates/pe-app/src/{tools.rs,panels/curves.rs,view/viewer.rs}`
- Test: inline

Samples here go through Task 12's job, with the photo, version and document checks.

- **Live marker.** While the pointer is over the image and the Curves panel is open, the worker samples the pixel under it. At most one sample is waiting; a newer position replaces it. The editor draws a vertical line at the sample's Curves input for the picked channel, and a dot where the curve sends it.
- **On-image adjustment** (`ImageTool::CurvePoint`, a button in the panel):
  - Pressing on the image samples the Curves input there.
  - It adds a point at that input on the picked channel's curve, or takes the point already within 2/255 of it. If adding it would make 17 points, it takes the nearest point instead.
  - Dragging up and down moves the point's output, one image-height drag being the full range. The drag is one undo step.
- **Eyedroppers:**
  - **Black** and **White** move each of R, G and B's curve end points so the sample's value maps to 0 or 1. The sample is clamped to 0..=1 and kept at least 1/255 from the other end.
  - **Grey** adds or moves a point on each of R, G and B at the sample's value, with output at the sample's luminance. Points within 1/255 are merged, never doubled.
  - Each click is one undo step, through `make_valid` *(R-C5)*.

- [ ] **Step 1:** Write tests:
  - On the image: `on_image_press_adds_a_point_at_the_sampled_input`; `pressing_near_an_existing_point_takes_it`; `vertical_drag_moves_the_output`.
  - Eyedroppers: `curve_black_and_white_eyedroppers_move_the_end_points`; `curve_grey_eyedropper_neutralises_the_sample` (traced output R = G = B within 1e-3); `curve_eyedroppers_never_double_a_point_or_pass_16`.
  - `marker_follows_the_latest_sample_only`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS; hand check. Commit: `feat(app): curves on the image, live marker and eyedroppers`.

---

### Task 15: Colour balance; saturation and vibrance

**Files:**
- Create: `crates/pe-app/src/panels/{balance.rs,saturation.rs}`
- Test: inline

- **Colour balance.** Temperature and Tint sliders, −100 to +100, with a blue-to-yellow and a green-to-magenta track; numeric fields; on/off; reset. Hidden for grey scans.
- **Saturation and Vibrance.** Two sliders, −100 to +100; on/off; reset. Hidden for grey scans.
- **Drags and resets.** Every slider drag is a token drag (Task 11). A double-click on a slider resets that slider.

- [ ] **Step 1:** Write tests: `sliders_clamp_to_their_range`; `double_click_resets_one_slider`; `panels_hidden_for_grey`. **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; hand check. Commit: `feat(app): colour balance, saturation and vibrance panels`.

---

### Task 16: Black-and-white and toning

**Files:**
- Create: `crates/pe-app/src/panels/bw_toning.rs`
- Test: inline

- **Black-and-white** (colour scans only). An on/off switch that is the conversion itself. Red, Green and Blue mix sliders (−200 to +300 %), showing their sum. Presets Neutral, Red filter, Orange filter, Yellow filter and Green filter (call C4).
- **Toning.** Offered when the photo is black-and-white: a grey scan, or B&W on (call C2). Otherwise it is shown disabled with "Turn on black-and-white to tone". A colour photo whose settings say toning is on (from a preset, or B&W switched off later) simply isn't toned *(B9)*.
  - Controls: Hue (an sRGB hue swatch) and Strength.
  - A Split option adds a second Hue and Strength for the shadows, and a Balance slider.
  - Presets: Sepia, Selenium, Cyanotype blue (call C8).

- [ ] **Step 1:** Write tests: `presets_set_the_documented_values`; `toning_needs_black_and_white_on_a_colour_photo`; `toning_is_offered_on_a_grey_scan`. **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; hand check on a colour and a grey scan. Commit: `feat(app): black-and-white and toning panels`.

---

### Task 17: Before and after

**Files:**
- Create: `crates/pe-app/src/before_after.rs`
- Modify: `crates/pe-app/src/{worker.rs,view/viewer.rs,view/gpu_tiles.rs,app.rs,shortcuts.rs}` *(B2)*
- Test: inline in `worker.rs`, `viewer.rs`, `gpu_tiles.rs`

**Interfaces** *(B2)*:
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub enum Stream { After, Before }
pub struct TileRequest { .., pub stream: Stream }
// the worker keeps one `Tiles` state (generation, request, rendering, finished) per stream;
// finished tiles and failures carry their stream; the GPU cache key is (stream, generation, tile)
```
- **What "before" is.** The document with every tone group off; film setup, input profile and turns are kept (call C1). It is built **once per after-document** (kept with it as an `Arc`), so its pointer is stable and it is never redrawn needlessly.
- **Two streams, kept apart.**
  - Each stream has its own generation. A request for one never clears the other's tiles.
  - `best_for` falls back only within a stream, so a missing after tile is never drawn from the before image. `retire_older_than` retires only within a stream.
  - The in-flight cap and the texture budget are split between the streams while both are used, and the before stream's tiles are dropped when the split view closes.
  - The engine's tone stage cache (Task 8) holds two entries. A before document has no tone, so it needs no stage.
- **Hold `\`** (backslash). The whole view shows the before stream while the key is held (read with `key_down`, not as a command), and a badge says "Before". It is ignored while a text field has focus.
- **Split view.** A top-bar button, and `Shift+\`, which egui reports as `Key::Pipe`. Before is on the left and after on the right, with a draggable divider starting in the middle. A slider drag redraws only the after stream.
- **One tool at a time.** Each tool panel's own on/off switch (Task 11) gives before/after for that one tool.

- [ ] **Step 1:** Write tests:
  - `before_document_keeps_film_profile_and_turns`;
  - `the_before_document_is_built_once`;
  - `two_streams_never_cancel_each_other` (worker: requests for both streams interleaved; tiles of both arrive);
  - `a_missing_after_tile_is_never_drawn_from_before` (gpu_tiles);
  - `releasing_the_key_shows_after_at_once`;
  - `split_draws_each_side_from_its_own_stream`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS; hand check, including the redraw rate in split view during a drag. Commit: `feat(app): before and after`.

---

### Task 18: Saved settings, copy from the previous photo, curve presets

**Files:**
- Create: `crates/pe-app/src/settings_presets.rs`
- Modify: `crates/pe-app/src/{session.rs,worker.rs,app.rs,panels/curves.rs}`
- Test: `crates/pe-app/tests/settings.rs`

**Interfaces:**
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Group { Balance, Levels, Curves, Saturation, BwToning }   // negative conversion and sharpening join in later stages
pub const PRESET_FORMAT: u32 = 1;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct SettingsPreset { pub name: String, pub format: u32, pub groups: GroupValues }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)] #[serde(default, deny_unknown_fields)]
pub struct GroupValues { pub balance: Option<Balance>, pub levels: Option<Levels>, pub curves: Option<Curves>, pub saturation: Option<Saturation>, pub bw: Option<BwMix>, pub toning: Option<Toning> }
pub fn preset_folder(dirs: &AppDirs) -> PathBuf;   // Documents/PhotoEditor/Presets (design 5.4)
pub enum Job { .., ListPresets { token: u64 }, SavePreset { token: u64, preset: SettingsPreset } }
pub enum Done { .., PresetsListed { token: u64, presets: Vec<Result<SettingsPreset, (String, String)>> }, PresetSaved { token: u64, result: Result<PathBuf, String> } }
pub fn apply(groups: &GroupValues, doc: &mut EditDoc, gray: bool);   // then make_valid
pub enum Action { .., ApplySettings(GroupValues), CopyFromPrevious(Vec<Group>) }
```

**Reading presets** *(R-C8)*:
- Only regular files ending `.json` are read (checked with `symlink_metadata`, so links and FIFOs are skipped), at most 500 of them, and each name at most 100 characters.
- Each file is at most 64 KB, read with a size cap and parsed through the bounded readers, `deny_unknown_fields` and `Tone::validate`.
- A file with a `format` higher than this build's is "made by a newer version of the app".
- A file that fails is listed as unusable with the reason, and never applied.

**Saving presets** *(R-C8)*. The pattern in `export/presets.rs` (a fixed-name temporary file, a silent replace, a delete by name) is **not** copied.
- A save writes a `create_new` temporary file with a random name, then moves it into place with `move_no_replace` (install.rs, made `pub` for pe-app). A copy-or-refuse is used on disks that can't move safely.
- A name already in use, compared without regard to case, is refused: "A preset called {name} already exists. Choose another name." (call C13). Nothing is ever replaced.
- Names reserved on Windows (CON, NUL, COM1 and the like), and names with a trailing dot or space, are refused.
- The app never deletes a preset.

**Using presets:**
- **Save settings…** names the preset and ticks which groups go in. Heals, Newton areas and geometry never do (design 5.4).
- **Apply settings…** applies a preset's groups as one undo step. On a grey photo, colour-only groups are skipped and toning still applies (Review Focus 7).
- **Copy from previous photo** applies the chosen groups from the last photo whose tone was edited in this session, as one undo step.
  - When `install` replaces the open photo with a **different** scan, the session remembers the outgoing one's scan path, version and `Tone`, if its tone isn't identity *(B10)*.
  - A reload of the same scan doesn't count, and the photo open now is never its own "previous".
- **Curve presets.** The Curves panel's menu lists presets holding Curves. Choosing one applies **only its Curves**, even from a preset with other groups (call C11). "Save curves…" saves a preset holding only Curves.

- [ ] **Step 1:** Write tests:
  - Files: `save_then_load_round_trips`; `bad_preset_files_are_refused` (empty, 10 MB, not JSON, an unknown group, a newer format, an out-of-range value, 10,000 curve points, a link, a folder named `x.json`); `a_name_in_use_is_refused_in_any_case`; `windows_reserved_names_are_refused`; `saving_never_replaces_or_deletes`.
  - Applying: `apply_is_one_undo_step`; `apply_leaves_film_profile_and_turns_untouched`; `colour_settings_on_a_grey_photo_apply_what_fits`; `the_curves_menu_applies_only_curves`.
  - Copy from previous: `copy_from_previous_photo_uses_the_last_other_photo_edited`; `a_reload_is_not_a_previous_photo`.
  - `a_presets_reply_for_an_old_token_is_ignored`.
- [ ] **Step 2:** Run `cargo test -p pe-app --test settings` → FAIL. **Step 3:** Implement. **Step 4:** PASS; hand check, including copying a preset file from the Mac to the PC. Commit: `feat(app): saved settings and copy from previous photo`.

---

### Task 19: Shortcuts, the top bar, the thumbnail cache

**Files:**
- Modify: `crates/pe-app/src/{shortcuts.rs,app.rs,strip/thumbs.rs,dirs.rs}`
- Test: inline; `crates/pe-app/tests/strip.rs`

**Shortcuts** (design 11.3: Photoshop's where a match exists; Cmd on the Mac, Ctrl on Windows; B11):

| Keys | Does |
|---|---|
| Cmd+L | Open and scroll to Levels |
| Cmd+M | Open and scroll to Curves |
| Cmd+B | Open Colour balance (Photoshop's Color Balance) |
| Cmd+U | Open Saturation |
| Cmd+Alt+Shift+B | Open Black-and-white |
| `\` (held) | Before |
| Shift+`\` (`Key::Pipe`) | Split view |

- egui's matching ignores extra Shift and Alt, so the table is checked in order and **Cmd+Alt+Shift+B comes before Cmd+B**. The test checks "first match wins" for every entry, not just duplicates.
- Stage 1's shortcuts stay. Cmd+M is checked by hand on the Mac against the system's Minimize.
- The full table goes in the handover.

**The top bar stays on one row.** With a long file name or several notices, the file name shortens with an ellipsis (the full name on hover). Notices collapse into a badge count, with the list on click. This was a stage 1 open item: *Export…* used to move.

**Thumbnail cache trim** *(R-C9)*. On start-up, on the worker, cached thumbnails beyond 200 MB in total are removed, oldest first. Only if every fence holds:
- the cache path is absolute and came from the system, not the relative fallback in `dirs.rs` (nothing is done otherwise);
- `<cache>/thumbs` is checked with `symlink_metadata` and skipped if it is a link or junction;
- there is no recursion;
- only regular, non-link files named `^[0-9a-f]{32}\.jpg$` are removed, plus `.jpg.tmp` files of that pattern older than one day (never one being written; B12).

Nothing outside that folder is ever touched.

- [ ] **Step 1:** Write tests:
  - `shortcut_table_first_match_wins`;
  - `long_name_keeps_the_bar_one_row` (the layout function's pure part);
  - `cache_trim_removes_oldest_beyond_budget`;
  - `cache_trim_never_leaves_its_folder` (a link inside pointing elsewhere: its target untouched; the folder itself a link: nothing done; a file with another name, a subfolder and a fresh `.jpg.tmp`: untouched; a relative cache path: nothing done).
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS. Commit: `feat(app): stage 2 shortcuts, one-row top bar, thumbnail cache trimmed`.

---

### Task 20: Checks and stage acceptance

- [ ] **Step 1:** Mac: the four gates; `cargo test --release -p pe-engine --test golden --test samples` with samples. The stage 1 golden files must pass unchanged (`git diff --exit-code` on them), and the two tone files within `golden.rs`'s ±2/65535 *(A14)*. Record in a new results file, `2026-11-14-stage-2-results.md` (and PLAIN).
- [ ] **Step 2:** PC: the same, including the two tone golden files on Windows (the Mac and PC must agree within the same tolerance) and the Windows identity hashes.
- [ ] **Step 3:** Speed on the laptop, with `--debug`, every number recorded against its target *(R-C16)*:
  - fit-view tone drag on `BAD.tif`, `Lots.tif` and the strip: edits drawn per second during the drag ≥ 15 (Mac ≥ 30), with and without split view;
  - open a 35 mm 8-bit scan to sharp < 2 s; open the 120 HDRi RAW to sharp < 6 s;
  - pan and zoom ≥ 30 frames a second;
  - export of a toned 120 frame < 30 s;
  - peak memory with a 120 HDRi RAW, the histogram and split view < 2.5 GB.
- [ ] **Step 4:** Photoshop comparisons (calls C6 and C10), Ste on both machines. Apply the same Levels numbers, and the same Curves points (entered by number), to one scan in both programs; the results should look the same at 100 %. Differences are recorded, and fixed if they matter to Ste.
- [ ] **Step 5:** Ste's acceptance (design 15, row 2). On both machines, Ste takes an 8-bit colour scan and an 8-bit black-and-white scan from open to exported final with tone and colour he is happy with, without Photoshop, using saved settings on a second frame of the same roll.
- [ ] **Step 6:** The Mac and PC stage reviews (as for stage 1), then the independent review of stage 2. Ste then decides on stage 2.

---

## Calls for Ste

Choices the design leaves open, made here so building can start. Each can be changed before or during the build. The PLAIN companion explains each.

| # | Call | Where |
|---|---|---|
| C1 | "Before" means every tone tool off, with film setup, colour profile and turns kept. Hold `\` to see it; `Shift+\` (or a button) for a split view with a draggable divider. | Task 17 |
| C2 | Toning is offered only when the photo is black-and-white (a grey scan, or black-and-white turned on). On a colour photo it is skipped. | Tasks 7, 16 |
| C3 | A toned greyscale scan exported with "Source" profile is written in Adobe RGB. A colour photo turned black-and-white may be written as greyscale (Gray Gamma 2.2) if chosen. | Task 8 |
| C4 | Black-and-white mix, on standard (Rec.709) primaries, so the filters behave like real filters. Neutral is R 21, G 72, B 7. Filters: Red 80/30/−10, Orange 60/50/−10, Yellow 40/70/−10, Green 10/100/−10. Each adds to 100, so grey stays grey. A red filter darkens a blue sky by about a stop and a half. | Tasks 3, 6, 16 |
| C5 | Saturation and vibrance work on the perceptual values and keep each pixel's true brightness. Vibrance does half as much to skin-coloured hues (sRGB hues 20° to 40°, fading over 10°). | Task 6 |
| C6 | In Levels and Curves, each colour channel's own setting applies first, then the master, as in Photoshop. To be confirmed by eye against Photoshop at the milestone. | Tasks 7, 12 |
| C7 | Temperature: the slider's ends move red and blue half a stop each, in opposite directions (a full stop between them). Tint moves green half a stop. Overall brightness is kept. Judged by eye; easy to retune. | Task 5 |
| C8 | Toning presets, in sRGB hues: Sepia (35°, 30 %), Selenium (320°, 15 %), Cyanotype blue (210°, 60 %). | Task 16 |
| C9 | Clipping overlay: clipped highlights red, clipped shadows blue (Lightroom's colours), switched on from the histogram's corners, and shown while Alt-dragging a Levels handle (Photoshop's way). Judged on the working colours, not the export profile. | Tasks 10, 11, 12 |
| C10 | The histogram shows the final image on the same scale as Levels (the perceptual encoding), from the picture size that fits the window. | Task 10 |
| C11 | "Save and load curve presets" are saved settings holding only Curves, in the same Presets folder. Choosing a preset from the Curves menu applies only its curves. | Task 18 |
| C12 | **A change to a confirmed design call (17, no. 10, "unlimited points"), agreed by Ste on 14 November** *(R-C14)*: up to 16 points per curve, a little above Photoshop's 14, so nothing done there is refused here, and a damaged file can't hold millions. | Task 3 |
| C13 | Saving a preset under a name already in use is refused; nothing is ever replaced, and the app never deletes presets. | Task 18 |
| C14 | `+` and `−` step between curve points, as in Photoshop; `Tab` keeps its usual meaning. | Task 13 |
| C15 | A toned photo can't be written in a greyscale profile (the toning would be lost); the app says so. | Task 8 |

## Open items from stage 1

| Item | In this plan? |
|---|---|
| S2-F1, S2-F2, S2-F3 (export) | Yes, Task 1 |
| R6-M1's remainder (display diagnostic, failing tiles) | Yes, Task 2 |
| The top bar wraps onto several rows | Yes, Task 19 |
| The thumbnail cache is never trimmed | Yes, Task 19 |
| UI-thread file work in the export window | Yes, Task 1 (the preset list and the strip's folder listing stay named exceptions) |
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
| 4.4 stale work dropped; a slider shows a coarser level first if needed | Task 9 (pacing; step 4.5), stage 1's coarse fallback |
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
| 13 tone slider at least 15 updates a second (30 on the Mac); the other targets kept | Tasks 9, 20 |
| 15 row 2 "done when" | Task 20, step 5 |
