# Stage 1: Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A working app on Mac and Windows that opens every sample scan correctly, shows it colour-managed in a tiled viewer, browses a folder, keeps versions in a sidecar, rotates by 90°, and exports TIFF/JPEG (including a cyanoneg-ready file) without ever touching the original.

**Architecture:** A Cargo workspace in which the engine crates (`pe-io`, `pe-color`, `pe-engine`, `pe-sidecar`) know nothing about the UI or GPU and are tested headlessly. `pe-app` (egui on wgpu) turns user actions into new `EditDoc` values and displays finished 8-bit tiles. One CPU pipeline serves preview and export.

**Tech Stack:** Rust (stable, edition 2024), `tiff` + `weezl` (TIFF), `lcms2` (colour), `jpeg-encoder` / `zune-jpeg`, `zip`, `serde`/`serde_json`, `blake3`, `rayon`, `sysinfo`, `same-file`, `eframe`/`egui` (wgpu backend), `rfd` (file dialogs), `thiserror`, `windows-sys` (Windows) and `objc2-app-kit` (macOS) for OS lookups. `cargo-deny` and GitHub Actions for CI.

**Reviewed:** first (in-house) review 2026-11-12, whose must-fix and should-fix findings are folded in below. Library versions the in-house review checked: tiff 0.11.3, weezl 0.2.1, lcms2 6.2.0 / lcms2-sys 4.0.7, jpeg-encoder 0.7.1, zune-jpeg 0.5.15, eframe/egui 0.37.0.

**Independent review 2026-11-12** (`docs/Reviews/PhotoEditor-production-readiness-review.md`): findings B1–B6 and M1–M4 are folded in below and marked with their number, for example *(B2)*; M5 is a design change (design 5.2). The finding-by-finding response, including where this plan departs from the reviewer's suggested fix (M1), is `docs/Reviews/2026-11-12-response-to-independent-review.md`.

**Independent review, round 2, 2026-11-12** (`docs/Reviews/PhotoEditor-production-readiness-review-round-2.md`): findings R2-B1 to R2-B5 and R2-M1 to R2-M3 are folded in below and marked with their number, for example *(R2-B2)*. The response is `docs/Reviews/2026-11-12-response-to-round-2-review.md`. Following that review's recommendation, the plan now has a **first milestone** (below) that builds and proves open → edit → save → close → reopen before anything else in the app.

**Independent review, round 3, 2026-11-12** (`docs/Reviews/PhotoEditor-final-pre-build-review-round-3.md`): a conditional go for the first milestone. Its findings R3-B1, R3-B2 and R3-M1 are folded in below and marked with their number. The response is `docs/Reviews/2026-11-12-response-to-round-3-review.md`.

**Spec:** `docs/superpowers/specs/2026-11-11-photo-editor-design.md` (sections 4, 5, 6, 11, 12.1, 13, 15 row 1). Sample facts: `docs/superpowers/specs/2026-11-09-photo-editor-requirements-in-progress.md`.

## Global Constraints

- The original scan is never opened for writing, never overwritten, never offered as an export target.
- `pe-io`, `pe-color`, `pe-engine`, `pe-sidecar` must not depend on `pe-app`, `egui`, `wgpu` or any windowing crate.
- No full-image `f32` buffer may exist at any time (preview, export or thumbnails). Float data exists only per tile or per row band.
- Dependencies: permissive licences only, enforced by `cargo deny check licenses` in CI with this allow-list: MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, Zlib, CC0-1.0, Unlicense, ISC, BSL-1.0, Unicode-3.0, IJG (`jpeg-encoder`), OFL-1.1 and Ubuntu-font-1.0 (egui's bundled fonts). No GPL, LGPL or MPL: the `directories` crate is not used because it pulls in an MPL-2.0 dependency. Anything outside the list needs the user's OK. Add each crate with `cargo add` and commit `Cargo.lock`.
- `zip` is added with `default-features = false, features = ["deflate"]`. `lcms2-sys` is pinned to its `static` feature so no machine links a system copy.
- Every public type derives `Debug` (the **Interfaces** blocks below often leave derives out to stay readable; the rule still applies to every type in them). Data types also derive `Clone, PartialEq` (plus `Copy` for small enums and ids). Error enums derive `Debug, thiserror::Error` and are not `PartialEq`; tests match them with `matches!`. Files under `tests/` begin with `#![allow(clippy::unwrap_used)]`.
- Colour: working space is linear ProPhoto (ROMM) primaries, D50, `f32`, unbounded (no clamping until quantisation). Conversions use relative colorimetric with black-point compensation. All 8-bit output is dithered with noise of at most ±0.5 of one step, so a value that is already exact in 8 bits passes through unchanged.
- Greyscale scans stay single-channel through the engine; they become RGB only at display/JPEG output.
- Performance targets, measured on the Windows laptop (8 GB): open 35mm 8-bit scan < 2 s; open ~300 MB 120 HDRi RAW < 6 s; pan/zoom ≥ 30 fps; export 120 frame as 16-bit TIFF < 30 s; peak memory with a 120 HDRi RAW open < 2.5 GB. A missed target is reported with the measured number, not relaxed.
- The UI thread never does pixel work or file I/O.
- User-facing errors are plain sentences saying what happened and what to do. No panic may reach the user from a bad file.
- **Sizes read from a file are untrusted *(B5)*.** Every dimension, count, offset and length taken from a TIFF, a sidecar zip or a JPEG is checked, with checked arithmetic, against the limits in Tasks 3, 6 and 12 **before** any allocation sized from it. Buffers sized from file contents are allocated with `try_reserve_exact`, so a refusal becomes an error message, not an abort.
- **Background work is bounded *(B6, R2-B4)*.** Every long-lived whole-image buffer in the process (each level of a loaded scan, its infrared page, a whole-image JPEG being exported) is counted by one memory ledger (`ScanMemory`, Task 6) with a fixed budget, and none is allocated until the ledger has granted the bytes. The one short-lived exception, a decoded LZW strip, is bounded separately and **across all readers** by the strip gate (Task 4, *R3-M1*): at most one large decoded strip exists in the process at a time. It appears in the memory total in Task 13a. Buffers are shared, not copied, between the open photo, a rebuild and an export. Wanting a tile never keeps a photo alive; tile work in flight is capped; one load, one export and one sidecar write run at a time (Tasks 13a, 14, 16).
- **Temporary files belong to the operation that made them *(B3)*.** They have a unique name, are created with `OpenOptions::create_new(true)`, and an operation deletes only the temporary files it created itself.
- None of the user's photographs are committed. CI uses generated fixtures only. Tests needing `samples/` skip when it is absent.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass before every commit.
- Work happens on branch `stage-1-foundation`. Pushing to GitHub needs the user's go-ahead (Task 1, step 6).
- Crate APIs named below (for `tiff`, `lcms2`, `eframe`, etc.) are from memory. Check the current docs of the pinned version before use; our own signatures in the **Interfaces** blocks are the contract.

## Review Focus

Inputs the spec implies but its own examples do not exercise, most likely first. Each is pinned by a test in the named task.

1. **Truncated or corrupt TIFF** (copy interrupted, file cut mid-strip): a plain error, no panic, app stays open. → Task 4 `truncated_file_is_an_error_not_a_panic`.
2. **Awkward paths** (non-ASCII such as `—`, spaces, `Copy (2)`, long names) for scan, sidecar and export on Windows. → Task 12 `sidecar_path_handles_unicode_and_parens`; Task 11 `export_to_unicode_path`.
3. **Save fails midway** (disk full, read-only folder, file locked by OneDrive): the previous sidecar is intact, a half-written export is removed, the user is told. → Task 12 `failed_save_leaves_previous_sidecar_intact`; Task 11 `failed_export_leaves_no_partial_file`.
4. **Scan changed or replaced under an existing sidecar** (re-scanned to the same name): edits are not silently applied to a different image. → Task 12 `fingerprint_mismatch_is_reported`.
5. **Folder full of things that are not usable scans** (hundreds of TIFFs, JPEGs, a CMYK TIFF, a zero-byte file): the strip lists only TIFFs, never blocks the UI, and shows a placeholder for unreadable ones. → Task 15 `strip_lists_only_tiffs_in_natural_order`, `unreadable_file_gets_placeholder`.

Added by the independent review:

6. **Saves that overlap, or the app closing mid-save** *(B1)*: an older save never lands after a newer one, an acknowledgement never marks newer edits as saved, and the window does not close with edits unwritten. → Task 14 `saves_for_one_scan_run_in_submission_order`, `stale_ack_does_not_clear_newer_edits`, `close_waits_for_everything_the_save_needs`.
7. **The first save after recovering from the backup** *(B2)*: the good backup is never replaced by the damaged main file. → Task 12 `save_after_recovery_keeps_the_good_backup`, `fault_at_every_step_never_loses_the_last_good_copy`.
8. **Two operations wanting the same temporary file** *(B3)*. → Task 11 `concurrent_exports_to_one_destination`, `cancel_removes_only_its_own_temp`.
9. **Changing the input profile before the first autosave** *(B4)*: the change, and any other unsaved edit, survives the rebuild. → Task 14 `profile_change_before_first_autosave_is_kept`.
10. **A small file that claims to be enormous** *(B5)*: refused before memory is allocated. → Task 3 `huge_claim_in_a_tiny_file_is_refused`; Task 12 `oversized_sidecar_entries_are_refused`.
11. **Flicking quickly between large photos** *(B6)*: memory stays bounded and stale work is skipped, not run. → Task 13a `dropping_a_photo_frees_its_scan`, `stale_tile_requests_are_skipped_not_rendered`; measured in Task 17 step 4.

Added by the round 2 review:

12. **A save that is still being prepared when the window closes or the photo is reopened** *(R2-B1)*. → Task 14 `submit_owns_the_snapshot_before_returning`, `close_waits_for_everything_the_save_needs`, `reopen_uses_the_unsaved_snapshot_not_the_disk`, `preview_failure_does_not_stop_the_save`.
13. **The same scan opened a second time** *(R2-B2)*: its first edit is saved, and nothing from the first opening can overwrite or acknowledge it. → Task 14 `first_edit_after_reopening_is_saved`, `ack_from_a_previous_opening_is_ignored`.
14. **A rebuild that fails, or finishes late, after other edits** *(R2-B3)*. → Task 14 `failed_rebuild_changes_nothing_else`, `obsolete_rebuild_results_are_ignored`, `rebuild_result_after_a_version_switch`, `rotation_during_a_rebuild_does_not_restart_it`.
15. **Exports queued across rebuilds; memory that has been asked for but not yet freed** *(R2-B4)*. → Task 16 `queued_exports_across_rebuilds_hold_one_level0`; Task 13a `load_waits_until_memory_is_really_free`; Task 6 `ledger_counts_and_releases`.
16. **Edits saved while it is still uncertain that they belong to this scan** *(R2-B5)*. → Task 14 `nothing_is_written_while_checking`, `missing_baseline_is_never_a_match`, `baseline_is_written_with_the_first_save`; Task 6 `replaced_file_is_not_mixed`, `hash_source_is_bound_to_its_source`.
17. **A scan folder that cannot be written** *(R2-M1)*. → Task 14 `fallback_is_one_logical_save`.
18. **Export sizes of zero, negative, not-a-number or enormous** *(R2-M3)*, from the dialog or from a preset file. → Task 11 `export_size_validation`, `oversized_jpeg_is_refused_before_allocation`; Task 16 `malformed_presets_are_dropped`.

## First milestone: open → edit → save → close → reopen

Recommended by the round 2 review, and adopted: the parts of this plan that the reviews found most fragile are the ones where separately specified components meet (save, close, reopen, rebuild, verification, memory). Those meetings are proved by running code before the rest of the app is built on them.

**Order.** Tasks 1, 1b, 2, 3, 4, 5, 6, 6b, 7, 8, 9, 10 (`write_jpeg` only), 12, then the non-visual parts of Tasks 13a and 14: `Worker` with `Job::Load`, `Job::Rebuild`, `Job::VerifyScan` and `Job::ReadProfile`; `PhotoState`; `SaveQueue` with the real `DiskWriter`; `RebuildState`; and `Session`, which holds every rule about what happens when. No window, viewer, thumbnail strip or export dialog yet.

**What it is.** A headless harness, `crates/pe-app/tests/persistence.rs`, that drives a real `Session` (Task 14) against real files in a temporary folder. `Session` is the window-free object that owns the `Worker`, the `SaveQueue` and the open photo and makes every decision about saving, leaving, closing, reloading, rebuilding and memory; the eframe app is a thin shell over it. So the harness runs the app's own decision code, not a second copy of it written for the tests. Its hooks block or fail the real `DiskWriter` at a named step, hold back a worker job, and delay `pump`.

**Acceptance tests** (each is defined in the task named; all must pass on Windows and macOS in CI before Task 13b starts):

| Scenario from the round 2 review | Test |
|---|---|
| Block the preview, request close → refused | Task 14 `close_waits_for_everything_the_save_needs` |
| A → B → A while A's save is blocked → A's latest edits, not stale disk | Task 14 `reopen_uses_the_unsaved_snapshot_not_the_disk` |
| Preview failure or absence → the edits are still saved | Task 14 `preview_failure_does_not_stop_the_save` |
| Save a high revision, reopen, first new edit persists | Task 14 `first_edit_after_reopening_is_saved` |
| Something late from the previous opening cannot overwrite the new state | Task 14 `ack_from_a_previous_opening_is_ignored` |
| Fail a write; edits stay owned and are retried | Task 14 `failed_save_is_kept_and_retried` |
| Fail a rebuild after a rotation, after a version switch, and after a newer request | Task 14 `failed_rebuild_changes_nothing_else`, `rebuild_result_after_a_version_switch`, `obsolete_rebuild_results_are_ignored` |
| Repeated rotations do not restart a rebuild | Task 14 `rotation_during_a_rebuild_does_not_restart_it` |
| Delay a hash mismatch through several edit cycles; the old sidecar survives | Task 14 `nothing_is_written_while_checking` |
| No baseline hash is never a match | Task 14 `open_decision_order`, `missing_baseline_is_never_a_match`, `baseline_is_written_with_the_first_save`, `changed_unsampled_region_is_caught_on_reopen` |
| Replace the source between reading the header and decoding; modify it while hashing | Task 6 `replaced_file_is_not_mixed`, `in_place_change_during_load_is_reported`, `hash_source_is_bound_to_its_source` |
| Read-only scan folder → fallback → close → reopen: idle, clean, edits load | Task 14 `fallback_is_one_logical_save` |
| Delay the app's handling of a release; allocation waits | Task 13a `load_waits_until_memory_is_really_free` |
| (in-house) An edit made after asking to switch photo; a photo released for memory | Task 14 `edit_during_a_pending_switch_is_not_lost`, `photo_released_for_memory_was_already_saved` |
| (in-house) Every outcome of the background check; no way to get stuck | Task 14 `every_check_result_leaves_checking` |
| (in-house) *Start again* through replaced, failed and reopened saves | Task 14 `start_again_survives_everything` |
| (in-house) A locked, newer-format or damaged edits file is never overwritten | Task 14 `locked_sidecar_is_not_treated_as_missing`, `newer_main_with_older_backup_is_never_overwritten`, `damaged_with_no_backup_needs_a_decision` |
| Every save step interrupted; the last good copy survives | Task 12 `fault_at_every_step_never_loses_the_last_good_copy` |
| (round 3, R3-B1) Recover from the backup, *Start again*, fail the save: still recoverable, copies not multiplied | Task 12 `start_again_over_a_damaged_file_stays_recoverable` |
| (round 3, R3-B2) A save finishes while newer edits exist; discard returns to exactly what was written | Task 14 `discard_after_an_overlapping_save_restores_what_was_written`, `older_ack_changes_nothing` |

The export scenarios (queued exports across rebuilds, export size validation) need Tasks 11 and 16 and are acceptance tests for those tasks, run in the same harness.

**Gate.** The results (test output on both platforms, plus the first-save and reopen timings from the laptop) are recorded in `2026-11-11-stage-1-results.md`. The viewer (Task 13b) is not started until they are green. This milestone is also the natural point for the next outside review, which can then look at working code and recorded results.

## File Structure

```
Cargo.toml                      workspace
rust-toolchain.toml  clippy.toml  deny.toml
.github/workflows/ci.yml
spikes/colour-passthrough/      throwaway (Task 1b)
crates/
  pe-testkit/src/lib.rs         TIFF fixture generator (dev-only)
  pe-io/src/
    lib.rs  error.rs  limits.rs
    tiff_read/{mod.rs,ifd.rs,pages.rs,pixels.rs}
    silverfast.rs               XMP → SilverFastInfo
    tiff_write.rs  jpeg_write.rs
    meta.rs                     ExportMeta, XMP builder, filename parser
  pe-color/src/{lib.rs,profiles.rs,transform.rs,quantize.rs}
  pe-color/profiles/*.icc      fixed built-in profile bytes
  pe-engine/src/
    lib.rs  error.rs
    raster.rs  pyramid.rs  scan.rs  fingerprint.rs  memory.rs  source.rs
    doc.rs  classify.rs  input_profile.rs  geometry.rs  history.rs
    cache.rs  render.rs
    resize.rs  export.rs
    examples/open_bench.rs
  pe-sidecar/src/{lib.rs,format.rs,store.rs,migrate.rs}
  pe-app/src/
    main.rs  app.rs  worker.rs  dirs.rs
    view/{transform.rs,viewer.rs,gpu_tiles.rs}
    display_profile.rs  notices.rs  shortcuts.rs  autosave.rs  save_queue.rs
    panels/film_setup.rs  versions.rs
    strip/{listing.rs,thumbs.rs,ui.rs}
    export/{presets.rs,dialog.rs,folder_memory.rs}
```

---

### Task 1: Toolchain, workspace and CI

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml`, `clippy.toml`, `deny.toml`, `.github/workflows/ci.yml`, `crates/*/Cargo.toml`, `crates/*/src/lib.rs` (empty), `crates/pe-app/src/main.rs`
- Modify: `.gitignore` (add `target/`)

**Interfaces:**
- Produces: workspace members `pe-testkit`, `pe-io`, `pe-color`, `pe-engine`, `pe-sidecar`, `pe-app`; command `cargo run -p pe-app`.

- [ ] **Step 1:** Rust is not installed on the Windows laptop (`cargo: command not found`). With the user's OK, install `rustup` (stable, MSVC host) and the Visual Studio C++ Build Tools (needed by Rust and by `lcms2-sys`). Verify: `cargo --version` prints a version.
- [ ] **Step 2:** Create branch `stage-1-foundation`. Create the workspace: `resolver = "3"`, `[workspace.package] edition = "2024"`, `license = "MIT"`, shared `[workspace.lints]` (clippy `unwrap_used = "deny"`), `clippy.toml` with `allow-unwrap-in-tests = true`. `deny.toml` with the licence allow-list from Global Constraints. `rust-toolchain.toml`: `channel = "stable"`, components `rustfmt`, `clippy`. `[profile.dev] opt-level = 1` and `[profile.dev.package."*"] opt-level = 3` so debug builds are usable on large images.
- [ ] **Step 3:** `pe-app/src/main.rs`: an `eframe` window (wgpu backend) titled `PhotoEditor` showing the text `No photo open`. eframe 0.37's `App` trait is implemented through `ui(&mut self, ui, frame)`; check the pinned version's trait before writing it. Set `NativeOptions.dithering = false` (the app does its own). Run `cargo run -p pe-app`; expected: the window appears.
- [ ] **Step 4:** `ci.yml`: on push and pull request; matrix `windows-latest`, `macos-latest`; steps `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and (one platform only) `cargo deny check licenses`; cargo cache. (Private repo: macOS minutes bill at 10×, so no other triggers.)
- [ ] **Step 5:** `cargo test --workspace` → `0 passed` with no errors; `cargo deny check licenses` → ok (if it reports a licence outside the allow-list, stop and ask the user). Commit: `chore: workspace, toolchain and CI`.
- [ ] **Step 6:** Ask the user before the first `git push -u origin stage-1-foundation`. After pushing, expected: both CI jobs green.

---

### Task 1b: Colour pass-through spike (throwaway)

Every display tile depends on one assumption: 8-bit values we put in an egui texture reach the screen unchanged, on both machines. The in-house review confirmed it on paper (egui-wgpu uses `Rgba8Unorm` textures and, on a non-sRGB surface, a shader path with no conversion; `CAMetalLayer.colorspace` defaults to nil and wgpu does not set it). This task confirms it on the real hardware before anything is built on it.

**Files:**
- Create: `spikes/colour-passthrough/` (a separate tiny binary, not a workspace member; deleted after stage 1)

- [ ] **Step 1:** Build a window that shows a texture of known patches: neutral steps 0, 16, 32 … 255; pure R, G, B at 64, 128, 255; and a 0–255 ramp. Log the surface format wgpu selected.
- [ ] **Step 2:** Windows laptop: take a screenshot (PrintScreen, paste into Paint, save PNG) and read the patch values. Expected: every patch equals the value put in, exactly. If the selected surface format is an `*Srgb` one and values differ, configure eframe/wgpu to prefer a non-sRGB format and repeat.
- [ ] **Step 3:** Mac (user runs it): use Digital Color Meter set to "Display native values" on each patch. Expected: equal to the values put in, ±1. If they differ, set the Metal layer's colour space explicitly to the display's and repeat; record what was needed.
- [ ] **Step 4:** Record the result and any required configuration in `docs/superpowers/plans/2026-11-11-stage-1-results.md`. If neither machine can be made to pass values through, stop and bring it to the user: the display design needs revisiting before Task 13b.

---

### Task 2: TIFF fixture generator (`pe-testkit`)

The reader must be tested against every layout found in the samples without committing photos, and without using the same library to write the fixtures that we use to read them.

**Files:**
- Create: `crates/pe-testkit/src/lib.rs`
- Test: same file, `#[cfg(test)]`

**Interfaces:**
- Produces:
```rust
pub enum Depth { U8, U16 }
pub enum Chan { Gray, Rgb }
pub enum Strips { PerRow, Single, Rows(u32) }
pub enum Comp { None, Lzw, LzwPredictor2 }
pub enum Endian { Little, Big }
pub struct PageSpec { pub width: u32, pub height: u32, pub depth: Depth, pub chan: Chan,
    pub strips: Strips, pub comp: Comp, pub icc: Option<Vec<u8>>, pub xmp: Option<String>,
    pub dpi: Option<f32>, pub software: Option<String> }
/// Deterministic pixel value used by every fixture: lets readers be checked exactly.
pub fn pattern(x: u32, y: u32, c: u32, depth: Depth) -> u16;   // later tasks write `pattern(x, y, c)` for short: depth is the page's
pub fn write_tiff(pages: &[PageSpec], endian: Endian) -> Vec<u8>;
/// The three-page SilverFast HDRi RAW layout: 16-bit RGB, an RGB thumbnail of (width/3 × height/3), 16-bit grey IR.
pub fn hdri_raw(width: u32, height: u32) -> Vec<u8>;
```
- `pattern` = `((x * 7 + y * 13 + c * 101) % 251) as u16`, scaled by 257 for `U16`.
- Every IFD is written **before** its pixel data, so a file cut short still has readable headers.
- LZW uses `weezl` (`Encoder::with_tiff_size_switch(BitOrder::Msb, 8)`). Predictor 2 differences each sample from the one to its left, per channel, in the sample's own width.

- [ ] **Step 0:** On a machine with `samples/`, dump TIFF tag 700 of `samples/35mm-colour/64_Bit_HDRi_RAW.tif` and record the exact element/attribute shape SilverFast uses for `Negative`, `Gamma`, `HDRScan`, `FilmType`. Save a trimmed copy with no personal data as `crates/pe-io/tests/data/silverfast_hdri.xmp`; `hdri_raw` embeds the same shape. Also note that file's strip layout and compression for Task 6b.
- [ ] **Step 1:** Write tests: `header_is_valid_for_both_endians` (bytes 0..4 are `II*\0` / `MM\0*`); `page_count_matches` (walk the IFD chain by hand, expect `pages.len()`); `uncompressed_single_strip_bytes_equal_pattern` (strip payload equals `pattern` values in file byte order).
- [ ] **Step 2:** Run `cargo test -p pe-testkit` → FAIL (not implemented).
- [ ] **Step 3:** Implement `write_tiff`, `pattern`, `hdri_raw` (page 3 photometric BlackIsZero; `hdri_raw` embeds the XMP from Step 0).
- [ ] **Step 4:** Because the `tiff` crate also uses `weezl`, our LZW fixtures are not fully independent of the reader. Add one golden written by different software: a committed script `crates/pe-io/tests/data/make_golden.py` (uses `tifffile`, already installed for cyanoneg) writes `golden_lzw_pred2_u16.tif`, a 16×8 RGB 16-bit LZW + predictor-2 image whose pixels follow `pattern`. Commit both the script and the 1 KB file.
- [ ] **Step 5:** Run → PASS. Commit: `test: TIFF fixture generator`.

---

### Task 3: TIFF structure, page roles and metadata (`pe-io`)

**Files:**
- Create: `crates/pe-io/src/{lib.rs,error.rs,silverfast.rs}`, `crates/pe-io/src/tiff_read/{mod.rs,ifd.rs,pages.rs}`
- Test: `crates/pe-io/tests/structure.rs`

**Interfaces:**
- Consumes: `pe_testkit::{write_tiff, hdri_raw, PageSpec, ...}`.
- Produces:
```rust
pub enum SampleDepth { U8, U16 }
pub enum Channels { Gray, Rgb }
pub enum Compression { None, Lzw { predictor2: bool } }
pub enum PageRole { Image, Thumbnail, Infrared }
pub struct PageInfo { pub index: usize, pub width: u32, pub height: u32, pub depth: SampleDepth,
    pub channels: Channels, pub compression: Compression, pub role: PageRole }
pub struct SilverFastInfo { pub negative: Option<bool>, pub gamma: Option<f32>,
    pub hdr_scan: Option<bool>, pub film_type: Option<String> }
pub struct ScanMeta { pub icc: Option<Vec<u8>>, pub xmp: Option<String>,
    pub silverfast: Option<SilverFastInfo>, pub dpi: Option<f32>, pub software: Option<String> }
#[derive(Debug, thiserror::Error)] pub enum IoError {
    #[error("This file can't be read ({0}).")] Read(String),
    #[error("This kind of TIFF isn't supported: {found}.")] Unsupported { found: String },
    #[error("The file appears to be damaged or incomplete.")] Truncated,
    #[error("This image is too large to open ({0}).")] TooLarge(String),
    /// Not a failure: another reader holds the one large decoded LZW strip (Task 4, R3-M1). Try again later.
    #[error("Busy reading another large file.")] Busy,
    #[error(transparent)] Os(#[from] std::io::Error) }
// limits.rs (B5): structural limits checked at `open`, before anything is allocated from a declared size
pub mod limits {
    pub const MAX_SIDE: u32 = 100_000;          // widest sample is 23,651 px
    pub const MAX_PIXELS: u64 = 500_000_000;    // largest expected scan is about 40 MP
    pub const MAX_PAGES: usize = 16;            // SilverFast writes at most 3
    pub const MAX_TAG_BYTES: usize = 64 << 20;  // ICC, XMP
    pub const MAX_LZW_EXPANSION: u64 = 4096;    // 12-bit LZW cannot expand further than this
}
pub struct TiffSource<R> { /* private */ }
impl<R: Read + Seek> TiffSource<R> {
    pub fn open(reader: R) -> Result<Self, IoError>;
    pub fn pages(&self) -> &[PageInfo];
    pub fn meta(&self) -> &ScanMeta;       // from the Image page
    pub fn image_page(&self) -> &PageInfo; // role == Image
    pub fn ir_page(&self) -> Option<&PageInfo>;
}
pub fn parse_silverfast_xmp(xmp: &str) -> Option<SilverFastInfo>;
```
- Role rules (`pages.rs`): the page with the most pixels is `Image` (first wins a tie). A `Gray`/`U16` page with exactly the Image page's width and height, where the Image page is `Rgb`, is `Infrared`. Every other page is `Thumbnail`.
- Unsupported (each names what was found): CMYK or other photometrics, bits other than 8/16, tiled layout, compression other than none/LZW, planar configuration 2, extra samples (alpha), sample format float.
- **Validation at `open` *(B5)*.** The `tiff` crate's `Limits` cap one decode buffer and one tag value; they are not a budget for the whole file, so `open` does its own checks, all with checked arithmetic, and all before any buffer is sized from the file:
  - the page chain has at most `MAX_PAGES` pages and never revisits an offset (a looping chain is `IoError::Read`);
  - for the `Image` and `Infrared` pages: width and height are 1..=`MAX_SIDE` and `width × height ≤ MAX_PIXELS`, otherwise `TooLarge` naming the dimensions;
  - the strip count equals `ceil(height / rows_per_strip)`, and every strip's `offset + byte_count` lies within the file's length, otherwise `Truncated`;
  - an uncompressed strip's byte count is at least `rows_in_strip × row_bytes`, otherwise `Truncated`;
  - an LZW strip's expected decoded size is at most `byte_count × MAX_LZW_EXPANSION`, otherwise `Truncated`. So a 200-byte file cannot make the reader allocate more than about 800 KB, whatever dimensions it declares.

  A `Thumbnail` page that fails these checks is kept in the page list but marked unreadable and never decoded. The check against the computer's memory is separate and lives in `pe-engine` (Task 6), because `pe-io` knows nothing about the machine.

- [ ] **Step 2:** Write tests:
  - `hdri_three_pages_get_roles`: `hdri_raw(64, 48)` → roles `[Image, Thumbnail, Infrared]`; `ir_page()` is index 2, `Gray`, `U16`, 64×48.
  - `two_page_silverfast_picks_full_res`: 100×80 RGB + 25×20 RGB → `image_page().index == 0`, second is `Thumbnail`.
  - `same_size_gray_next_to_gray_is_not_ir`: two 32×32 Gray U16 pages → no `ir_page()`.
  - `metadata_is_read`: ICC bytes round-trip exactly; `dpi == Some(300.0)`; `software == Some("SilverFast 9.2.6")`.
  - `silverfast_xmp_parsed`: the data file → `negative == Some(true)`, `gamma == Some(1.0)`, `hdr_scan == Some(true)`, `film_type == Some("<Standard>")`.
  - `xmp_without_silverfast_is_none`: an Adobe-only packet → `None`.
  - `cmyk_is_unsupported_with_reason`: hand-built CMYK header → `Unsupported { found }` where `found` contains `CMYK`.
  - `big_endian_parses`: `Endian::Big` fixture → same `PageInfo` as little-endian.
  - `undecodable_extra_page_is_skipped`: an RGB image page followed by an IFD declaring JPEG compression → `open` succeeds, second page is `Thumbnail`.
  - `large_xmp_is_read`: a 2 MiB XMP packet → `meta().xmp` has the full length.
  - `huge_claim_in_a_tiny_file_is_refused` (Review Focus 10): three hand-built headers under 1 KB each: 90,000 × 90,000 → `Err(TooLarge)`; 20,000 × 20,000 RGB 16-bit uncompressed whose strip runs past the end of the file → `Err(Truncated)`; the same size as one LZW strip with a 100-byte payload → `Err(Truncated)`. All three return from `open`.
  - `page_chain_is_bounded`: an IFD whose next-page pointer is its own offset → `Err`, returning promptly; a chain of 17 valid pages → `Err(Unsupported)` whose text names the page count.
  - `oversized_tag_is_refused`: an XMP tag declaring 65 MiB → `Err`.
  - `hostile_headers_allocate_almost_nothing` (round 2 note on B5): in its own test binary (`tests/limits.rs`) with a counting `#[global_allocator]`, each header from `huge_claim_in_a_tiny_file_is_refused` and `oversized_tag_is_refused` is opened → the peak allocation during the call stays under 1 MiB. This checks the order of operations in the real decoder integration, not just the result.
- [ ] **Step 3:** Run `cargo test -p pe-io --test structure` → FAIL.
- [ ] **Step 4:** Implement. Use the `tiff` crate's decoder to read tags (`get_tag_u8_vec` for ICC 34675 and XMP 700 via `Tag::Unknown`). Walk pages with `read_directory`/`ifd_pointer` rather than only `next_image`, so a secondary page the crate cannot decode (for example a JPEG thumbnail) is recorded as a `Thumbnail` and skipped instead of failing the file. Set the decoder's `Limits` explicitly (defaults are 256 MiB decode buffer and 1 MiB per tag value, which a large XMP block or a single 16-bit LZW strip exceeds): tag values up to `MAX_TAG_BYTES`, decode buffer up to the largest validated strip of the file and never more than 1 GiB. Run the `open` validation above before the first pixel read. `parse_silverfast_xmp` by plain string/regex extraction (no XML dependency), accepting `Yes`/`No` and numeric gamma.
- [ ] **Step 5:** Run → PASS. Commit: `feat(io): TIFF structure, page roles, SilverFast metadata`.

---

### Task 4: TIFF pixel reading (`pe-io`)

**Files:**
- Create: `crates/pe-io/src/tiff_read/pixels.rs`
- Test: `crates/pe-io/tests/pixels.rs`

**Interfaces:**
- Consumes: Task 3 types.
- Produces:
```rust
pub enum Samples { U8(Vec<u8>), U16(Vec<u16>) }   // interleaved, native-endian in memory
impl Samples { pub fn len(&self) -> usize; pub fn with_len(depth: SampleDepth, n: usize) -> Self; }
impl<R: Read + Seek> TiffSource<R> {
    /// Rows y0..y0+rows of `page`, interleaved. Rows may be requested in any order.
    pub fn read_rows(&mut self, page: usize, y0: u32, rows: u32) -> Result<Samples, IoError>;
    /// Same, into a caller-owned slice of the page's depth (avoids a second copy of the whole image on load).
    pub fn read_rows_into_u8(&mut self, page: usize, y0: u32, rows: u32, out: &mut [u8]) -> Result<(), IoError>;
    pub fn read_rows_into_u16(&mut self, page: usize, y0: u32, rows: u32, out: &mut [u16]) -> Result<(), IoError>;
}
```
- Uncompressed strips are read by seeking to `strip_offset + (y − strip_first_row) × row_bytes` and reading only the requested rows (this is the "stream, don't slurp" rule for Photoshop's 100 MB+ single strips). LZW strips are decoded whole, one strip at a time, with the most recently decoded strip cached so sequential row reads do not re-decode. A file stored as one large LZW strip therefore has a transient equal to the decoded strip (up to about 220 MB for a 120 frame); this is accepted, **once per process, not once per reader** (next point). Get strip offsets and byte counts from the tags and seek on the decoder's inner reader (`inner()`), honouring `byte_order()` for 16-bit samples.
- **The strip gate *(R3-M1)*.** Each reader keeps its own decoded strip, and a load can run beside two thumbnail jobs, so without a shared limit three large strips could exist at once (about 660 MB for 120 frames). `pe-io` therefore has one process-wide gate:
  ```rust
  pub const LARGE_STRIP_BYTES: u64 = 16 * 1024 * 1024;   // decoded size
  /// Process-wide. Held by at most one reader at a time.
  pub struct StripPermit { /* releases the gate on Drop */ }
  pub fn try_large_strip_permit() -> Option<StripPermit>;
  pub fn large_strip_in_use() -> bool;                    // for tests and the memory report
  ```
  A reader about to decode an LZW strip whose decoded size is above `LARGE_STRIP_BYTES` must hold the permit. It takes it **before allocating** the strip buffer and keeps it **for as long as it holds that buffer**: until the reader is dropped, or the cached strip is replaced by a small one. Moving from one large strip to the next keeps the same permit, and the old buffer is freed before the new one is allocated. If the permit is taken, `read_rows*` returns `IoError::Busy` at once and allocates nothing: `pe-io` never waits. Callers decide what `Busy` means: `load_scan` retries every 50 ms, checking `cancel` between tries (Task 6); a thumbnail job is put back on the wanted list and tried again later (Task 15). Small strips need no permit; with three readers they total at most 48 MiB. Uncompressed strips are never held whole, so they are not involved.

- [ ] **Step 1:** Write tests. A helper `check(spec, endian)` writes a 37×29 fixture, reads it in three uneven row bands, and asserts every sample equals `pattern(x, y, c)`.
  - `matrix_roundtrips`: `check` over every combination of `Depth {U8,U16}` × `Chan {Gray,Rgb}` × `Comp {None,Lzw,LzwPredictor2}` × `Strips {PerRow,Single,Rows(8)}` × `Endian {Little,Big}` (72 cases).
  - `single_strip_uncompressed_reads_only_requested_bytes`: wrap the cursor in a counting reader; 4000×3000 RGB U8 single strip; `read_rows(0, 1500, 2)`; bytes read after `open` ≤ `2 × 4000 × 3 + 65536` (the whole strip is 36 MB, so this still proves no slurp).
  - `ir_page_reads`: `hdri_raw(64, 48)`, `read_rows(2, 0, 48)` equals the pattern for a Gray U16 page.
  - `rows_out_of_range_is_error`: `read_rows(0, 29, 1)` → `IoError::Read`.
  - `truncated_file_is_an_error_not_a_panic` (Review Focus 1): for each of `Comp::None` and `Comp::Lzw`, cut the file to 60% length → `open` returns `Err(IoError::Truncated)` (the strip table now points past the end of the file, which `open` checks) and does not panic. Then cut to 6 bytes: `open` returns `Err` and does not panic.
  - `damaged_strip_is_an_error_not_a_panic`: an LZW fixture of full length with the middle of one strip overwritten by random bytes → `open` succeeds; reading that strip returns `Err` or pixels, never a panic, and never more than the strip's expected size is produced (the decoder stops at the expected byte count).
  - `golden_from_other_software`: `tests/data/golden_lzw_pred2_u16.tif` (written by tifffile) reads back equal to `pattern`.
  - `zero_byte_file_is_error`: empty input → `Err`, no panic.
  - `one_large_lzw_strip_at_a_time` (R3-M1), in its own test binary `tests/strip_gate.rs` because the gate is process-wide (every other fixture in the workspace keeps its LZW strips under `LARGE_STRIP_BYTES`): three readers on three generated 2800×2600 RGB 8-bit single-strip LZW files (about 21 MB decoded) with no thumbnail page. Reader 1 reads a row → `Ok`, `large_strip_in_use()`. Readers 2 and 3 read a row → `Err(Busy)`, and a counting allocator shows neither allocated more than 1 MiB. Reader 1 reads further rows of the same strip → `Ok`. Drop reader 1 → `!large_strip_in_use()`; reader 2 now reads → `Ok`; reader 3 is still `Busy`. Drop all → not in use. A reader that fails part-way through decoding a large strip (damaged data) also releases the permit.
  - `small_strips_need_no_permit`: with the permit held by one reader, a second reader on a per-row-strip LZW file reads everything.
- [ ] **Step 2:** Run `cargo test -p pe-io --test pixels --test strip_gate` → FAIL.
- [ ] **Step 3:** Implement `read_rows`.
- [ ] **Step 4:** Run → PASS. Commit: `feat(io): TIFF pixel reading for all sample layouts`.

---

### Task 5: Colour (`pe-color`)

**Files:**
- Create: `crates/pe-color/src/{lib.rs,profiles.rs,transform.rs,quantize.rs}`, `crates/pe-color/profiles/*.icc`
- Test: `crates/pe-color/tests/color.rs`

**Interfaces:**
- Produces:
```rust
#[derive(Debug, thiserror::Error)] pub enum ColorError {
    #[error("This colour profile can't be read.")] BadProfile,
    #[error("This colour profile doesn't suit this kind of image ({0}).")] Mismatch(String) }
/// Plain data: bytes plus facts read once. Holds no lcms handle, so it is Send + Sync + Clone.
#[derive(Clone, Debug, PartialEq)] pub struct IccProfile { /* Arc<[u8]>, description, is_gray, hash */ }
impl IccProfile {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ColorError>;
    pub fn bytes(&self) -> &[u8];     pub fn description(&self) -> &str;
    pub fn is_gray(&self) -> bool;    pub fn hash(&self) -> u64;      // of the bytes; used in cache keys
    pub fn srgb() -> Self;        pub fn adobe_rgb() -> Self;   pub fn prophoto() -> Self;
    pub fn display_p3() -> Self;  pub fn gray_gamma22() -> Self;
    pub fn linear_adobe_rgb() -> Self;      pub fn linear_gray() -> Self;
}
#[derive(Clone, Copy, Debug, PartialEq)] pub enum Ch { Gray, Rgb }
/// Encoded integers in a source profile → linear working f32 (1 channel for grey, 3 for RGB).
pub struct ToWorking { /* */ }
impl ToWorking {
    pub fn new(src: &IccProfile, ch: Ch) -> Result<Self, ColorError>;
    pub fn apply_u8(&self, src: &[u8], dst: &mut [f32]);
    pub fn apply_u16(&self, src: &[u16], dst: &mut [f32]);
}
/// Working f32 → destination-profile encoded f32 in 0..=1 (clamped here, and only here).
pub struct FromWorking { /* */ }
impl FromWorking {
    pub fn new(dst: &IccProfile, src_ch: Ch, dst_ch: Ch) -> Result<Self, ColorError>;
    pub fn apply(&self, src: &[f32], dst: &mut [f32]);
}
/// `x0` = column of the first pixel, `row` = its row: noise depends on position only.
pub fn quantize_u8(src: &[f32], dst: &mut [u8], x0: u32, row: u32, channels: u32);
pub fn quantize_u16(src: &[f32], dst: &mut [u16]);   // rounded, no dither
```
- **Threading (from the in-house review of lcms2 6.2.0):** an lcms `Profile` is neither `Sync` nor `Clone`, and a default `Transform` is neither `Send` nor `Sync`. So `IccProfile` stores bytes only and a `Profile` is parsed inside `ToWorking::new` / `FromWorking::new`; every transform is created with its own `ThreadContext` and the no-cache flag plus black-point compensation (`Transform::new_flags_context(ThreadContext::new(), …)`), which is the combination lcms2 marks `Send + Sync`. Check the exact flag and pixel-format type names in the pinned version's docs.
- **Built-in profiles are fixed bytes in `profiles/`, loaded with `include_bytes!`**, so descriptions are meaningful in other software and bytes (and so cache keys and exported files) are identical on every run and machine. Source them from a CC0 compact-profile set if its licence is confirmed when adding; otherwise generate each once with lcms2 with explicit description and copyright tags and commit the result. Required descriptions (tests check `contains`, case-insensitive): `sRGB`, `Adobe RGB`, `ProPhoto`, `Display P3`, `Gray Gamma 2.2`, `Linear Adobe RGB`, `Linear Gray`. cyanoneg recognises sRGB by the description containing `srgb`, so that word must be present.
- Grey working data is linear luminance (Y). `FromWorking` with `src_ch = Gray`, `dst_ch = Rgb` replicates grey to a neutral in the destination.
- **Dither:** before rounding to 8 bits add uniform noise in (−0.5, +0.5) of one step, taken from a hash of `(x, row)` and shared by all channels of that pixel (so grey stays neutral); clamp to 0..=255. Output is deterministic, and tiles or row bands join invisibly.
- **Precision note:** a round trip through the linear working space is not bit-exact for 16-bit pure-gamma profiles in channels very near zero (an `f32` error of 1e-7 in linear becomes about 30 sixteen-bit steps after gamma 2.2 encoding near black). Tests therefore compare in linear light or relax the bound **for the near-zero channel only, never for the other channels of the same pixel** *(M3)*; this is far below visibility. The size of the relaxed bound is measured, not assumed (Step 5).

- [ ] **Step 1:** Write tests:
  - `types_are_thread_safe`: `fn assert_sync<T: Send + Sync>() {}` called for `IccProfile`, `ToWorking`, `FromWorking` (a compile-time check).
  - `srgb_white_and_mid_grey`: sRGB u8 `[255,255,255]` → `[1,1,1]` ±1e-4; `[128,128,128]` → `[0.2159; 3]` ±1e-3.
  - `gray_gamma22_mid`: grey u8 `128` → `0.2195` ±1e-3.
  - `linear_profiles_are_identity_on_neutrals`: `linear_gray` u16 `32768` → `0.5` ±1e-4.
  - `wide_gamut_survives_working_space`: Adobe RGB u16 pure red → working → `FromWorking(linear_adobe_rgb)` → `[1,0,0]` ±1e-5. (This shows a wide but in-gamut colour is carried exactly. Adobe RGB red lies inside ProPhoto, so it does **not** prove the working space is unclipped; the next test does.)
  - `working_space_keeps_out_of_range_values` *(M3)*: build, in the test, a matrix profile whose primaries lie outside ProPhoto (ACES AP0 primaries, D50-adapted, linear) with lcms2; its u16 pure green through `ToWorking` gives `[−0.1686, 1.0832, 0.0100]` ±0.002 (the value worked out by hand from the two sets of primaries with a Bradford adaptation, and confirmed independently by the round 2 review): **one component well below 0 and one well above 1**, where a clamped pipeline would give `[0, 1, 0.01]`. Converting back through `FromWorking` of the same profile returns `[0,1,0]` ±1e-4. *(R2-M2: an earlier version of this plan said an ICC conversion cannot produce values above 1. That was wrong for an unbounded conversion between different primaries, as this value shows.)* The resizer's own overshoot is a separate check in Task 11.
  - `out_of_gamut_is_clamped_only_at_output`: the same red through `FromWorking(srgb)` → every value within `0..=1`, red ≥ 0.99.
  - `builtin_descriptions`: each built-in's `description()` contains its required text; `srgb().description().to_lowercase().contains("srgb")`.
  - `builtin_bytes_are_stable`: `srgb().hash() == srgb().hash()` and `from_bytes(srgb().bytes()) == srgb()`.
  - `garbage_profile_is_error`: `from_bytes(&[0u8; 64])` → `Err(BadProfile)`.
  - `dither_preserves_mean`: 256×256 field of `100.5/255` → values only 100 or 101, mean in `100.45..=100.55`.
  - `dither_leaves_exact_values_alone`: field of `100.0/255` → every value exactly 100.
  - `dither_is_deterministic_and_position_based`: quantising a row in one call equals quantising its two halves separately with the right `x0`.
  - `dither_keeps_grey_neutral`: RGB field with equal channels → every output pixel has `r == g == b`.
  - `transform_is_shared_across_threads`: one `ToWorking` used from 8 `rayon` tasks gives the same output as single-threaded.
- [ ] **Step 2:** Run `cargo test -p pe-color` → FAIL.
- [ ] **Step 3:** Implement with the `lcms2` crate (float formats on the working side: a transform with a float side is a true float transform, so u8/u16 input is not squeezed through 16 bits).
- [ ] **Step 4:** Run → PASS.
- [ ] **Step 5 *(M3)*:** Measure the near-black round-trip error with the committed profiles and the real transform settings: an `#[ignore]`d test `measure_near_black_roundtrip` sends **every 16-bit value 0..=65535** in one channel (the other two at 0, then at 32768, then at 65535; for the grey profile, the single channel) through `ToWorking` → `FromWorking` → `quantize_u16` for Adobe RGB, sRGB, ProPhoto and Gray Gamma 2.2. For each profile and each surrounding-channel case it prints the largest error anywhere in the range, and the highest input value at which the error exceeds 1 step (the threshold). Sweeping the whole range is what makes the threshold a measurement: a sweep that stopped at 1023 could not show where the errors end *(R2-M2)*. Run it on **both** Windows and macOS and record both sets of numbers in `2026-11-11-stage-1-results.md`. Commit the resulting threshold and bound as named constants in `crates/pe-color/src/precision.rs` (the larger of the two platforms' values, rounded up to the next power of two), with the measured figures in the comment beside them; Task 11's test uses those constants. If the bound exceeds 64 steps or the threshold exceeds 1023, stop and report it rather than widening the tolerance.
- [ ] **Step 6:** Commit: `feat(color): ICC profiles, working-space transforms, dithered quantise`.

---

### Task 6: Raster, pyramid, scan loading, fingerprint (`pe-engine`)

**Files:**
- Create: `crates/pe-engine/src/{lib.rs,error.rs,raster.rs,pyramid.rs,scan.rs,fingerprint.rs,memory.rs,source.rs}`
- Test: `crates/pe-engine/tests/scan.rs`

**Interfaces:**
- Consumes: `pe_io::{TiffSource, Samples, ScanMeta, Channels, SampleDepth}`, `pe_color::IccProfile`.
- Produces:
```rust
// memory.rs (R2-B4): one ledger for every large pixel buffer in the process
pub struct ScanMemory { /* budget, bytes in use */ }
pub struct Reservation { /* gives its bytes back to the ledger when dropped */ }
impl Reservation {
    /// Split off `bytes` of this grant for one buffer. None if the grant is too small. Each part returns its
    /// own bytes when dropped, so a whole operation can be granted once, up front, and carved up as it goes.
    pub fn take(&mut self, bytes: u64) -> Option<Reservation>;
}
impl ScanMemory {
    pub fn new(budget_bytes: u64) -> Arc<Self>;
    /// None if `bytes` more would exceed the budget. Nothing is allocated before this succeeds.
    pub fn reserve(self: &Arc<Self>, bytes: u64) -> Option<Reservation>;
    pub fn could_ever_fit(&self, bytes: u64) -> bool;   // bytes <= budget
    pub fn used(&self) -> u64;   pub fn budget(&self) -> u64;
}
pub fn scan_budget(total_ram_bytes: u64) -> u64;   // total / 4

// raster.rs, pyramid.rs
/// A pixel buffer at native depth. Owns the `Reservation` for its bytes, so the ledger falls when it is dropped.
pub struct Raster { pub width: u32, pub height: u32, pub channels: u8, pub samples: Samples, /* reservation */ }
impl Raster { pub fn alloc(width: u32, height: u32, channels: u8, depth: SampleDepth, grant: &mut Reservation)
    -> Result<Self, EngineError>; }   // checked size, take from the grant, then try_reserve_exact; TooLarge on any refusal
/// The reduced levels (level 1 upward) and what they were averaged with.
pub struct Reduced { pub levels: Vec<Arc<Raster>>, pub built_for: u64 }   // IccProfile::hash of the input profile they were averaged with
pub fn level_dims(width: u32, height: u32) -> Vec<(u32, u32)>;   // pure; level 0 first
/// Bytes of the reduced levels of an image this size; and of a whole scan (level 0 + reduced levels + IR page).
/// Checked arithmetic: None on overflow.
pub fn reduced_bytes_needed(width: u32, height: u32, channels: u8, depth: SampleDepth) -> Option<u64>;
pub fn scan_bytes_needed(header: &ScanHeader) -> Option<u64>;
/// `grant` must hold at least `reduced_bytes_needed`. Reads no file.
pub fn build_reduced(level0: &Raster, lin: &Linearizer, built_for: u64, grant: Reservation, p: &Progress)
    -> Result<Reduced, EngineError>;

// source.rs (R2-B5): the opened file, and what it looked like
/// Size, modified time and file identity (volume + file index on Windows, device + inode elsewhere).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceStamp { pub len: u64, pub modified_ms: Option<i64>, pub file_id: Option<(u64, u64)> }
/// What the header says, before any pixels are read.
pub struct ScanHeader { pub image: PageInfo, pub ir: Option<PageInfo>, pub meta: ScanMeta }
/// One read-only handle on the scan. Everything the open sequence reads goes through it.
pub struct SourceFile { /* File, path */ }
impl SourceFile {
    pub fn open(path: &Path) -> Result<Self, EngineError>;
    pub fn stamp(&self) -> std::io::Result<SourceStamp>;        // from the handle, not from the path
    pub fn header(&mut self) -> Result<ScanHeader, EngineError>;
    pub fn fingerprint(&mut self, width: u32, height: u32) -> std::io::Result<Fingerprint>;
}
/// Whole-file blake3, in 1 MiB blocks, of the file at `path`, **only if it is the file described by `expected`**:
/// identity, length and modified time are compared before the first block and again after the last.
/// `Err(SourceChanged)` if they differ either time. `Ok(None)` when cancelled.
pub fn hash_source(path: &Path, expected: SourceStamp, cancel: &AtomicBool) -> Result<Option<String>, EngineError>;

// scan.rs, fingerprint.rs
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Fingerprint { pub file_len: u64, pub width: u32, pub height: u32, pub sample_hash: String }
/// A loaded scan. Cloning is cheap: the pixel buffers are shared, never copied.
#[derive(Clone)]
pub struct Scan { pub id: u64,   // unique per load in this process; kept by `with_reduced` and `level0_only` (same pixels)
    pub path: PathBuf, pub level0: Arc<Raster>, pub reduced: Arc<Reduced>,
    pub ir: Option<Arc<Raster>>,   // IR: full resolution only until stage 5 needs more
    pub meta: Arc<ScanMeta>, pub fingerprint: Fingerprint, pub source: SourceStamp }
impl Scan {
    pub fn level_count(&self) -> u8;                 // 1 + reduced.levels.len()
    pub fn level(&self, level: u8) -> &Raster;       // 0 is level0
    pub fn level_for_zoom(&self, screen_px_per_image_px: f32) -> u8;
    pub fn smallest_level(&self) -> Arc<Raster>;     // at most 512 px on its long side
    /// The same level 0 and metadata with no reduced levels and no IR page: all an export needs (R2-B4).
    pub fn level0_only(&self) -> Scan;
    /// The same level 0 and IR page with different reduced levels (B4, R2-B3).
    pub fn with_reduced(&self, reduced: Reduced) -> Scan;
}
pub struct Progress<'a> { pub report: &'a (dyn Fn(f32) + Sync), pub cancel: &'a AtomicBool }
/// `opened` is the stamp taken from `src` before anything was read from it. `grant` must hold at least
/// `scan_bytes_needed`: the whole load is granted once, before the first buffer is allocated.
pub fn load_scan(src: &mut SourceFile, opened: SourceStamp, lin: &Linearizer, built_for: u64,
    grant: Reservation, p: &Progress) -> Result<Scan, EngineError>;
pub fn peek_meta(path: &Path) -> Result<(PageInfo, ScanMeta), EngineError>;  // header only; for the thumbnail strip
/// Small sRGB RGBA preview without loading the image: the Thumbnail page if present, else the Image page
/// read with row/column subsampling. Used by the thumbnail strip so only this module touches the reader.
pub fn quick_preview(path: &Path, input: &IccProfile, max_edge: u32) -> Result<(u32, u32, Vec<u8>), EngineError>;
/// Per-value linearisation of the scan's encoding, so pyramid levels average in linear light.
pub struct Linearizer { /* u8/u16 → f32 table and inverse */ }
impl Linearizer { pub fn identity() -> Self; pub fn from_profile(p: &IccProfile) -> Self; }
#[derive(Debug, thiserror::Error)] pub enum EngineError {
    #[error(transparent)] Io(#[from] pe_io::IoError), #[error(transparent)] Color(#[from] pe_color::ColorError),
    #[error("There isn't enough memory free for this ({needed_mb} MB needed).")] TooLarge { needed_mb: u64 },
    #[error("This file changed while it was being read. Open it again.")] SourceChanged,
    #[error("Cancelled.")] Cancelled, /* later tasks add variants */ }
```
- Deviation from spec 4.3, permitted by spec section 18: each level is one contiguous buffer at native depth rather than a set of 512 px tile objects. Tiling applies to rendering and caching (Task 9).
- Levels: each is `ceil(w/2) × ceil(h/2)` of the previous, 2×2 box filter (edge pixels average what exists), stopping at the first level whose longer side is ≤ 512. Averaging converts through `Linearizer`. `level_for_zoom(z)`: the largest `L` with `2^L ≤ 1/z`, capped to the last level; `0` when `z ≥ 1`.
- **Memory ledger *(B5, R2-B4)*.** One `ScanMemory`, created at start-up with `scan_budget(total RAM)` (2 GiB on the 8 GB laptop), is shared by everything that holds whole-image buffers. A level-0 raster, an IR raster, each reduced level and a whole-image JPEG export buffer (Task 11) are each allocated from a `Reservation`, and each returns its bytes only when it is actually dropped. **An operation is granted all it needs in one `reserve` call before it allocates anything** (`scan_bytes_needed` for a load, `reduced_bytes_needed` for a rebuild) and carves its buffers out of that grant with `take`; so an operation either has everything it needs or has allocated nothing, and can never be refused half-way with memory in hand. So the ledger counts **every distinct live buffer, whoever holds it**: the open photo, a load in progress, a rebuild, a tile being rendered, a running or queued export. It does not rely on any component reporting what it holds, and it cannot be satisfied by a promise to release: `reserve` succeeds only when the bytes are really free. The largest expected scan (120 HDRi RAW: level 0 about 220 MB, reduced levels about 73 MB, IR page about 73 MB) uses about 367 MB of it.
- **Sharing instead of copying.** `Scan` holds its three large parts by `Arc`. A rebuild of the reduced levels (`with_reduced`) and an export (`level0_only`) share level 0 with the open photo; neither makes or keeps a second copy of it. This is what keeps the number of full-size buffers equal to the number of loads that are still alive: one per opening of a photo, however many rebuilds and exports that opening has had. (Opening the same file a second time is a new load with its own level 0; Task 16 keeps exports from accumulating across openings.)
- **Rebuilding the reduced levels *(B4, R2-B3)*.** `build_reduced` works from level 0 in memory. It reads no file, cannot be affected by the file changing, and by construction uses the same pixels as the open photo. Its only failure modes are cancellation and `TooLarge` from the ledger.
- **One opened source *(R2-B5)*.** The open sequence opens the scan **once** (`SourceFile::open`) and takes `stamp()` from that handle before reading anything. Header, fingerprint and pixels are all read through the same handle, so a file swapped in by rename part-way through cannot be mixed with the one that was opened: the handle stays on the original file. After the last row, `load_scan` takes `stamp()` again and returns `SourceChanged` if length or modified time differ from `opened` (an in-place write during the read). What this does and does not establish: it rules out mixing two files, and it catches in-place writes that change the length or the modified time. It is not a proof that no byte changed during the read: a writer that keeps the length and whose write falls inside the filesystem's timestamp resolution (2 s on FAT) is not seen. That residual is listed under known limits.
- **Fingerprint: a fast heuristic, with explicit limits *(M1, R2-B5)*.** `sample_hash` is the blake3 hex of the first 1 MiB, the last 1 MiB, and 32 blocks of 64 KiB whose start offsets are spread evenly over the bytes in between (`start_i = 1 MiB + i × (middle_len − 64 KiB) / 31`; the whole file if it is shorter than 4 MiB). About 4 MiB and 34 seeks: a few milliseconds against open targets of 2 s and 6 s. It is used for two things: finding the edits that belong to a scan (orphan and fallback lookup), and a **quick decision on open** about whether stored edits may be trusted:

  | On open (first row that applies; the ordered list in Task 14 is the authority) | State (Task 14 `ScanMatch`) | What may happen to the stored edits |
  |---|---|---|
  | No stored edits | `Trusted` | Nothing stored yet. The first save records a whole-file hash and the stamp. |
  | Fingerprint differs | `Unconfirmed` | Shown, not saved over, not exported, until the user chooses *Keep edits* or *Start again*. |
  | The edits came from the save queue (submitted earlier in this run by a photo that was itself trusted), and their recorded modified time equals the file's | `Trusted` | Used normally (their first save, which records the hash, may still be in the queue). |
  | No stored whole-file hash | `Unconfirmed` | As for a differing fingerprint. A missing baseline is never treated as a match, whatever the modified time says. |
  | Stored modified time equals the file's | `Trusted` | Used normally. **This is a heuristic acceptance, not a verification.** |
  | Otherwise (the modified time differs) | `Checking` | Shown, **not saved over and not exported**, while `hash_source` runs in the background. Equal to the stored hash → `Trusted`. Anything else, including a failure to read → `Unconfirmed`. |

  The stored whole-file hash is always present in a sidecar this app has written, because it is computed as part of the **first save** for a scan (Task 14), bound by `hash_source` to the stamp of the file that was loaded. It is never a separate background job that closing the photo could cancel.

  What the `Trusted` fast path does not catch: a change to the scan that keeps its length, leaves the modified time equal to the stored one (which includes any rewrite inside the filesystem's timestamp resolution, not only deliberate timestamp restoration), and touches none of the 34 sampled regions. In that case stored edits would be applied to changed pixels without a warning. This is the price of not reading the whole file on every open, and it is stated as a known limit, not as a guarantee. The original scan is never modified in any case.
- `load_scan` allocates level 0 and the IR raster from its grant, reads in bands of 256 rows straight into the level-0 buffer (`read_rows_into_*`), reports progress, checks `cancel` between bands, then calls `build_reduced`. A band read that returns `IoError::Busy` (the strip gate, Task 4, *R3-M1*) is retried every 50 ms, checking `cancel` each time; it is not an error. `load_scan` drops its reader, and so the permit, before `build_reduced` (levels built with `rayon`). The IR page is loaded at full resolution with no reduced levels.
- **Open order (the caller's job, fixed here because the reduced levels depend on it):** `SourceFile::open` → `stamp` → `header` → `fingerprint` → the sidecar, or `classify` (Tasks 7 and 14) → `resolve_input_profile` → `Linearizer::from_profile` → `load_scan`. This sequence runs **once per photo, when it is opened**. A later change of input profile does not repeat it: it calls `build_reduced` on the level 0 already in memory (Task 14 "Rebuild").
- `Linearizer`: a forward table (256 or 65,536 entries) and an **inverse lookup table** (4,096 entries with linear interpolation), not a search. `from_profile` detects a linear profile (its neutral ramp is the identity to within one step) and returns the `identity()` form, which skips both tables and averages integers directly; so raw files take the fast path without the caller choosing it. `built_for` is always the profile's hash. For LUT-based profiles the neutral ramp is an approximation: force the table monotonic. This only affects views below 100%.
- `impl From<pe_io::Channels> for pe_color::Ch`, and `Channels::count() -> u8`, live here; `Raster.channels` is that count.

- [ ] **Step 1:** Write tests (each uses its own `ScanMemory`, so none depends on the machine's RAM):
  - `level_dimensions`: `level_dims(4569, 3018)` → 4569×3018, 2285×1509, 1143×755, 572×378, 286×189. `level_dims(23651, 3021)` → 7 entries ending 370×48. (Pure function: no large buffers in the test.)
  - `tiny_image_has_one_level`: 1×1 and 300×200 → `level_count() == 1`, and `smallest_level()` is level 0.
  - `downsample_is_linear_light`: 2×2 sRGB U8 grey checkerboard `[0,255,255,0]` with `Linearizer::from_profile(&srgb())` → level-1 pixel `188` ±1 (a gamma-space average would give 128).
  - `level_for_zoom_values`: 5-level scan: `1.0→0`, `2.0→0`, `0.5→1`, `0.3→1`, `0.25→2`, `0.01→4`.
  - `load_hdri_fixture_has_ir`: `hdri_raw(600, 400)` written to a temp file → `scan.ir.is_some()`, the IR raster is 600×400 one channel, level 0 equals `pattern`.
  - `cancel_stops_load`: `cancel` preset to true → `Err(EngineError::Cancelled)` and `mem.used() == 0` afterwards.
  - `load_waits_for_the_strip_gate` (R3-M1; in the test binary `tests/strip_gate.rs` of `pe-engine`): hold the permit; start `load_scan` of a single-strip LZW file above `LARGE_STRIP_BYTES` on a thread → it does not finish; release → it finishes with the right pixels and `!large_strip_in_use()`. Again with the permit never released and `cancel` set after 200 ms → `Err(Cancelled)`, `mem.used() == 0`.
  - `fingerprint_changes_when_bytes_change`: flip one byte in the first MiB → different `sample_hash`; same file twice → equal.
  - `fingerprint_samples_the_middle` *(M1)*: a 40 MiB file of pseudo-random bytes; flip one byte inside each of the 32 middle blocks in turn → the `sample_hash` differs every time. Flip one byte in a gap between blocks → `sample_hash` is equal (this documents the limit) and `hash_source` gives a different hash.
  - `ledger_counts_and_releases` (R2-B4): load a fixture → `mem.used()` equals `scan_bytes_needed` exactly (level 0 + reduced levels + IR, checked against `level_dims`), and each load has a different `Scan::id`; `scan.clone()`, `level0_only()` and `with_reduced(build_reduced(..))` add only the bytes of any new reduced levels; dropping every `Scan` returns `used()` to 0.
  - `reserve_refuses_past_the_budget`: budget 16 MiB; `reserve(scan_bytes_needed)` for a 3000×2000 RGB U16 fixture (36 MB) → `None`, `could_ever_fit` is false, `used()` is 0. `scan_bytes_needed` for `u32::MAX` sides → `None` (checked arithmetic). `load_scan` given a grant one byte too small → `Err(TooLarge)` before any pixel is read.
  - `grant_is_all_or_nothing`: a grant of exactly `scan_bytes_needed` → the load succeeds and the grant is used up; `take` beyond what is left → `None`; dropping a carved-off part returns only that part's bytes.
  - `linear_profile_takes_the_identity_path`: `Linearizer::from_profile(&linear_adobe_rgb())` averages a 2×2 block `[0, 65535, 65535, 0]` to 32768 ±1 with no table lookups (stat counter).
  - `rebuild_reads_no_file` (B4): load a fixture, delete the file, `build_reduced` with another `Linearizer` → `Ok`; `with_reduced` shares level 0 (`Arc::ptr_eq`).
  - `replaced_file_is_not_mixed` (R2-B5): `SourceFile::open`, `stamp`, `header`; then replace the path with a different valid TIFF of other dimensions by rename; `fingerprint` and `load_scan` through the original handle → the scan has the **original** file's dimensions and pixels. (Where the OS refuses the rename because the file is open, the test asserts that refusal instead.)
  - `in_place_change_during_load_is_reported` (R2-B5): with a test hook that runs between two row bands, append bytes to the file → `Err(SourceChanged)`; the same hook rewriting one pixel and setting the modified time forward → `Err(SourceChanged)`.
  - `hash_source_is_bound_to_its_source` (R2-B5): `hash_source` with the true stamp → `Ok(Some(_))`, equal on a second call; with a stamp whose `modified_ms` or `file_id` differs → `Err(SourceChanged)`; with a hook that appends to the file after the first block → `Err(SourceChanged)`; `cancel` preset → `Ok(None)`.
- [ ] **Step 2:** Run `cargo test -p pe-engine --test scan` → FAIL.
- [ ] **Step 3:** Implement. `Linearizer::from_profile` transforms a neutral ramp through `ToWorking` and tabulates luminance.
- [ ] **Step 4:** Run → PASS. Commit: `feat(engine): raster pyramid, scan loading, fingerprint, memory ledger`.

---

### Task 6b: Real-sample smoke test

Reader problems with real SilverFast and Photoshop files must surface now, not at the end.

**Files:**
- Create: `crates/pe-engine/tests/samples.rs`, `crates/pe-engine/examples/open_bench.rs`

- [ ] **Step 1:** `samples.rs`: skip with a printed note when neither `samples/` nor `PE_SAMPLES` exists. For every file: hash it; `peek_meta` and `load_scan` (with `Linearizer::identity()` for now) succeed; dimensions, channels, depth and page roles match the table in Task 17 step 1; hash it again and assert the bytes are unchanged.
- [ ] **Step 2:** `open_bench.rs`: prints load seconds and peak resident memory for one file (`cargo run --release -p pe-engine --example open_bench -- <file>`).
- [ ] **Step 3:** Run both on the Windows laptop. For any file that fails, first add a generated fixture reproducing its layout to Task 4's matrix, then fix the reader. Record load times for `Lots.tif`, `BAD.tif`, `64_Bit_HDRi_RAW.tif` and the 23,651 px strip in `2026-11-11-stage-1-results.md`. If the 16-bit LZW `Edited.tif` is slow enough to threaten the 6 s target at 120 size, decode strips in parallel with `weezl` directly.
- [ ] **Step 4:** Commit: `test: real-sample smoke test and load benchmark`.

---

### Task 7: Edit document, film setup, input profile, geometry (`pe-engine`)

**Files:**
- Create: `crates/pe-engine/src/{doc.rs,classify.rs,input_profile.rs,geometry.rs}`
- Test: `crates/pe-engine/tests/doc.rs`

**Interfaces:**
- Produces:
```rust
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)] pub enum ScanType { DevelopedPositive, RawNegative, RawPositive }
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)] pub enum FilmKind { ColourNegative, BwNegative, Slide }
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FilmSetup { pub scan_type: ScanType, pub film: FilmKind, pub souped: bool }
#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Geometry { pub quarter_turns: u8 }           // 0..=3, clockwise
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum InputProfileChoice { Auto, Srgb, AdobeRgb, GrayGamma22, LinearAdobeRgb,
    /// A profile the user picked from a file: stored by value so the sidecar works on the other computer.
    Custom { name: String, icc_base64: String } }
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct EditDoc { pub film: FilmSetup, pub input_profile: InputProfileChoice, pub geometry: Geometry }
pub fn classify(meta: &ScanMeta, channels: Channels, folder_default: Option<&FilmSetup>) -> FilmSetup;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Notice { AssumedSrgb, AssumedGrayGamma22, AssumedLinearAdobeRgb, RawNegativeNotConverted }
pub fn resolve_input_profile(meta: &ScanMeta, channels: Channels, doc: &EditDoc)
    -> Result<(IccProfile, Option<Notice>), EngineError>;
impl Geometry {
    pub fn rotate_cw(&self) -> Self;  pub fn rotate_ccw(&self) -> Self;
    pub fn output_size(&self, src_w: u32, src_h: u32) -> (u32, u32);
    /// Source pixel that lands at output (x, y).
    pub fn source_of(&self, x: u32, y: u32, src_w: u32, src_h: u32) -> (u32, u32);
}
```
- `classify` — scan type: `negative == Some(true)` and `gamma == Some(1.0)` → `RawNegative`; else `gamma == Some(1.0)` and `hdr_scan == Some(true)` → `RawPositive`; else `DevelopedPositive`. Film: `RawNegative` → `ColourNegative` (Rgb) / `BwNegative` (Gray); `RawPositive` → `Slide`; `DevelopedPositive` → the folder default's film if given, else `ColourNegative` (Rgb) / `BwNegative` (Gray). `souped`: folder default's value, else `false`.
- `resolve_input_profile` with `Auto`: embedded ICC → that profile, no notice. No ICC: `RawNegative` → `linear_adobe_rgb()`/`linear_gray()` + `RawNegativeNotConverted`; `RawPositive` → `linear_adobe_rgb()`/`linear_gray()` + `AssumedLinearAdobeRgb`; Rgb → `srgb()` + `AssumedSrgb`; Gray → `gray_gamma22()` + `AssumedGrayGamma22`. Any explicit choice → that profile, no notice. A chosen RGB profile on a grey scan (or the reverse) is an error.
- `source_of` for one clockwise turn of a `W×H` source: output is `H×W` and `(x, y) ← (y, H−1−x)`.

- [ ] **Step 1:** Write tests:
  - `classify_table`: (negative=Yes,gamma=1,Rgb) → RawNegative/ColourNegative; same Gray → RawNegative/BwNegative; (negative=No,gamma=1,hdr=Yes,Rgb) → RawPositive/Slide; no SilverFast info, Gray → DevelopedPositive/BwNegative; no info, Rgb, folder default Slide+souped → DevelopedPositive/Slide/souped=true.
  - `resolve_table`: one assertion per rule above, checking both the profile description and the notice.
  - `mismatched_profile_is_error`: grey scan with `InputProfileChoice::AdobeRgb` → `Err`.
  - `rotation_maps_corners`: 2×3 source, one clockwise turn → output 3×2; `source_of(0,0) == (0,2)`, `source_of(2,0) == (0,0)`, `source_of(2,1) == (1,0)`.
  - `four_turns_is_identity`: `rotate_cw` ×4 → `quarter_turns == 0`; `rotate_ccw` from 0 → 3.
  - `doc_serde_roundtrip`: `EditDoc` → JSON → `EditDoc` equal.
- [ ] **Step 2:** Run `cargo test -p pe-engine --test doc` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run → PASS. Commit: `feat(engine): edit document, film setup, input profile, rotation`.

---

### Task 8: Undo history (`pe-engine`)

**Files:**
- Create: `crates/pe-engine/src/history.rs`
- Test: inline `#[cfg(test)]`

**Interfaces:**
- Produces:
```rust
pub struct History<T: Clone + PartialEq> { /* Vec<Arc<T>>, cursor, open coalesce tag */ }
impl<T: Clone + PartialEq> History<T> {
    pub fn new(initial: T) -> Self;
    pub fn current(&self) -> &Arc<T>;
    pub fn commit(&mut self, next: T);                           // no-op if equal to current; clears redo
    pub fn commit_coalesced(&mut self, next: T, tag: &'static str); // replaces the top step while the same tag is open
    pub fn end_coalesce(&mut self);
    pub fn undo(&mut self) -> bool;   pub fn redo(&mut self) -> bool;
    pub fn can_undo(&self) -> bool;   pub fn can_redo(&self) -> bool;
}
```

- [ ] **Step 1:** Write tests: `commit_then_undo_redo`; `equal_commit_is_noop` (history length unchanged); `commit_after_undo_clears_redo`; `drag_collapses_to_one_step` (20 `commit_coalesced(_, "levels")` then `end_coalesce` → one `undo` returns to the pre-drag value); `different_tag_starts_new_step`; `undo_at_start_returns_false`.
- [ ] **Step 2:** Run `cargo test -p pe-engine history` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(engine): undo history with drag coalescing`.

---

### Task 9: Tile cache and renderer (`pe-engine`)

**Files:**
- Create: `crates/pe-engine/src/{cache.rs,render.rs}`
- Test: `crates/pe-engine/tests/render.rs`

**Interfaces:**
- Consumes: `Scan`, `EditDoc`, `Geometry`, `resolve_input_profile`, `ToWorking`, `FromWorking`, `quantize_u8`.
- Produces:
```rust
pub const TILE: u32 = 512;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct TileId { pub level: u8, pub tx: u32, pub ty: u32 }
pub fn cache_budget(total_ram_bytes: u64) -> u64;      // clamp(total / 8, 256 MiB, 4 GiB)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CacheKey { pub scan: u64 /* Scan::id: these exact pixels, not the heuristic fingerprint */, pub input: u64 /* IccProfile::hash */,
    pub reduced: u64 /* Reduced::built_for of the levels the tile was read from; 0 for level 0 */, pub id: TileId }
pub struct TileCache { /* byte-budgeted LRU, thread-safe */ }
impl TileCache {
    pub fn new(budget_bytes: u64) -> Self;
    /// If two threads miss the same key both may compute; the first insert wins and both get that Arc.
    pub fn get_or_insert(&self, key: CacheKey,
        make: impl FnOnce() -> Result<Arc<[f32]>, EngineError>) -> Result<Arc<[f32]>, EngineError>;
    pub fn bytes_used(&self) -> u64;   pub fn clear(&self);
    /// Names the one scan whose tiles may be stored and drops every other entry. A `get_or_insert` for any
    /// other scan still computes and returns its tile but stores nothing, so late work for a photo that has
    /// been left cannot refill the cache (B6).
    pub fn set_scan(&self, scan: u64);
}
#[doc(hidden)] pub struct RenderStats { pub working_tiles_made: u64, pub transforms_built: u64 }
pub const GUTTER: u32 = 1;
/// `width` × `height` is the tile's own area. `rgba` holds (width + 2·GUTTER) × (height + 2·GUTTER) pixels:
/// the tile plus a one-pixel border of the real neighbouring pixels (M2).
pub struct DisplayTile { pub id: TileId, pub width: u32, pub height: u32, pub rgba: Vec<u8> }
pub struct Renderer { /* Scan (shared buffers), Arc<TileCache>, cached transforms */ }
impl Renderer {
    /// The cache is app-wide and shared, so switching photo never holds two caches.
    pub fn new(scan: Scan, cache: Arc<TileCache>) -> Self;
    #[doc(hidden)] pub fn stats(&self) -> RenderStats;
    /// Size of the image after geometry, at `level`.
    pub fn output_size(&self, doc: &EditDoc, level: u8) -> (u32, u32);
    pub fn tiles_in(&self, doc: &EditDoc, level: u8, x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<TileId>;
    /// Working-space tile in *source* orientation; cached under the full `CacheKey` (scan, input profile, reduced levels, tile).
    pub fn working_tile(&self, doc: &EditDoc, id: TileId) -> Result<Arc<[f32]>, EngineError>;
    /// Finished 8-bit tile in *output* orientation, in the display profile, dithered.
    pub fn display_tile(&self, doc: &EditDoc, id: TileId, display: &IccProfile) -> Result<DisplayTile, EngineError>;
    /// One band of working-space rows in output orientation at level 0, for export. `out.len() == rows × out_w × channels`.
    /// Reads the source directly and does not touch the tile cache, so an export never evicts the viewer's tiles.
    pub fn working_rows(&self, doc: &EditDoc, y0: u32, rows: u32, out: &mut [f32]) -> Result<(), EngineError>;
    pub fn channels(&self) -> u8;
}
/// The small sRGB picture stored in the sidecar, made from one small level (Task 14 `PreviewSource`).
/// Needs no `Renderer`, no tile cache and no scan: only the level, the profile and the document.
pub fn render_preview(level: &Raster, input: &IccProfile, doc: &EditDoc, max_edge: u32)
    -> Result<(u32, u32, Vec<u8>), EngineError>;   // width, height, RGB8 in output orientation
```
- Tiles are `TILE`-aligned; edge tiles are smaller. `display_tile` ids address the output-orientation grid; it gathers the source pixels it needs via `Geometry::source_of` from one or more cached working tiles.
- **Gutter *(M2)*.** Each display tile is rendered with a one-pixel border taken from the neighbouring image pixels, through the same pipeline and with the same position-based dither, so a border pixel is byte-identical to the same pixel in the neighbouring tile. At the edge of the image the border repeats the edge pixel. The viewer draws only the inner area (Task 13b); the border exists so that linear filtering at a tile edge blends with the true neighbour, as it would in one continuous image.
- The cache key includes the input profile's hash, so changing Film setup or input profile invalidates working tiles and changing rotation does not. It also includes, for tiles above level 0, which reduced levels they were read from (`Reduced::built_for`), so a tile drawn from the old levels while a rebuild is running is never served after the new levels are swapped in *(R2-B3)*.
- `Renderer` keeps its lcms transforms: one `ToWorking` per input-profile hash and one `FromWorking` per display-profile hash, built on first use. A transform is never built per tile.

- [ ] **Step 1:** Write tests:
  - `cache_budget_values`: 8 GiB → 1 GiB; 32 GiB → 4 GiB; 1 GiB → 256 MiB.
  - `cache_evicts_least_recent_and_stays_under_budget`: budget of 3 tiles' bytes; insert 5; `bytes_used() ≤ budget`; the first key calls `make` again, the fifth does not.
  - `failed_make_caches_nothing`: `make` returns `Err` → the error is returned and the next call runs `make` again.
  - `edge_tiles_are_partial`: 600×400 scan, level 0 → 2 tiles; second is 88×400.
  - `cache_keeps_only_the_named_scan` (B6): `set_scan(1)`; insert a key with `scan: 1` and one with `scan: 2` → the second returns its tile but `bytes_used()` counts only the first; `set_scan(2)` → `bytes_used() == 0`.
  - `gutter_holds_the_neighbours_pixels` (M2): 1100×600 pattern fixture → tile (0,0)'s right border column equals tile (1,0)'s first inner column, byte for byte, and tile (1,0)'s left border column equals tile (0,0)'s last inner column; the same for the top and bottom borders of tiles (0,0) and (0,1); at the image's outer edges the border equals the adjacent inner pixels. Repeated with one clockwise turn.
  - `display_tile_matches_direct_transform`: sRGB U8 fixture, display = sRGB → `display_tile` RGB (inner area) equals the source bytes ±1 (dither) for every pixel.
  - `grey_scan_renders_neutral_rgb`: Gray fixture → every display pixel has `r == g == b` ±1 and alpha 255.
  - `rotation_does_not_recompute_working_tiles`: render, rotate clockwise, render again → `stats().working_tiles_made` unchanged.
  - `transforms_are_built_once`: render 20 tiles → `stats().transforms_built == 2`.
  - `working_rows_bypass_the_cache`: `working_rows` over the whole image → `cache.bytes_used()` unchanged.
  - `rotated_display_tile_is_correct`: 600×400 pattern fixture, one clockwise turn → output 400×600; pixel `(x, y)` equals source `(y, 399−x)`.
  - `working_rows_equal_tiles`: `working_rows` for rows 500..530 equals the same rows assembled from `working_tile`s, for 0 and 1 quarter turns.
  - `tiles_from_old_reduced_levels_are_not_reused` (R2-B3): render a level-1 tile; `with_reduced` built for another profile and a new `Renderer` on the same cache; render the same tile → `working_tiles_made` goes up by one (a miss, not the stale entry). A level-0 tile is a hit.
  - `preview_is_small_and_oriented`: `render_preview` of a 400×300 level with one clockwise turn and `max_edge` 256 → 192×256; a grey level gives `r == g == b`.
  - `wide_strip_tiles`: 23651×64 fixture → level 0 has 47 tiles across; the last is 99 px wide.
- [ ] **Step 2:** Run `cargo test -p pe-engine --test render` → FAIL.
- [ ] **Step 3:** Implement. Tile bodies run on the caller's thread; callers parallelise across tiles with `rayon`.
- [ ] **Step 4:** Run → PASS. Commit: `feat(engine): tile cache and renderer`.

---

### Task 10: Writers and metadata (`pe-io`)

**Files:**
- Create: `crates/pe-io/src/{tiff_write.rs,jpeg_write.rs,meta.rs}`
- Test: `crates/pe-io/tests/write.rs`, `crates/pe-io/tests/meta.rs`

**Interfaces:**
- Produces:
```rust
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ExportMeta { pub film_stock: Option<String>, pub camera: Option<String>,
    pub location: Option<String>, pub copyright: Option<String> }
impl ExportMeta { pub fn is_empty(&self) -> bool; }
pub fn build_xmp(meta: &ExportMeta) -> String;
#[derive(Debug, PartialEq, Default)]
pub struct FilenameGuess { pub roll: Option<String>, pub film_stock: Option<String>,
    pub camera: Option<String>, pub location: Option<String>, pub frame: Option<u32> }
pub fn parse_filename(stem: &str) -> FilenameGuess;
pub struct TiffWriteOpts { pub width: u32, pub height: u32, pub channels: Channels, pub depth: SampleDepth,
    pub lzw: bool, pub icc: Option<Vec<u8>>, pub ppi: Option<f32>, pub meta: Option<ExportMeta> }
pub struct TiffWriter { /* */ }
impl TiffWriter {
    pub fn create(file: File, opts: TiffWriteOpts) -> Result<Self, IoError>;
    pub fn write_rows(&mut self, rows: &Samples) -> Result<(), IoError>;   // whole rows, in order
    pub fn finish(self) -> Result<(), IoError>;
}
pub struct JpegWriteOpts { pub width: u32, pub height: u32, pub quality: u8, pub icc: Vec<u8>,
    pub ppi: Option<f32>, pub meta: Option<ExportMeta> }
pub fn write_jpeg<W: std::io::Write>(out: W, opts: JpegWriteOpts, rgb8: &[u8]) -> Result<(), IoError>;   // a file, or a Vec<u8> for previews and thumbnails
```
- TIFF: one strip per 64 rows (`rows_per_strip` before the first strip); ICC in tag 34675 (the crate writes a byte slice as type BYTE where the ICC spec says UNDEFINED: confirm that our reader, tifffile and Photoshop or Preview all accept the file, and write the tag as UNDEFINED by hand if any does not); XMP in tag 700; `Copyright` in tag 33432; camera in `Model` (272); `Software = "PhotoEditor"`; resolution tags in inches. No metadata tags when `meta` is `None` or empty.
- XMP (only fields that are set): `dc:rights` = copyright; `dc:subject` = film stock; `dc:description` = `Film: <stock>`; `tiff:Model` = camera; `Iptc4xmpCore:Location` = location. Values are XML-escaped.
- JPEG: always RGB 8-bit (grey photos are replicated to RGB by the caller); ICC (`add_icc_profile`), XMP (`add_app_segment`) and a minimal EXIF block with `Model` and `Copyright` (`add_exif_metadata`) so the details show in the OS file properties; density from `ppi`. The whole 8-bit image is passed in one buffer (about 110 MB for a 120 frame; this is 8-bit, so the no-float-buffer rule holds).
- `parse_filename`: strip a trailing `_<digits>` as `frame`. Split the rest on `" - "`. Leading parts that are all digits or at most 3 characters are joined with `" - "` as `roll`. Of the remaining parts `r`: 3 or more → `film_stock`, `camera`, `location` (the rest joined with `" - "`); 2 → `film_stock`, `location`; 1 → `film_stock`. No `" - "` at all → only `frame`. Results are suggestions the user confirms; wrong guesses on irregular names are expected.

- [ ] **Step 1:** Write tests (`write.rs`), reading back with Task 3/4's reader:
  - `tiff16_rgb_roundtrip`: 70×130 pattern, LZW on and off → pixels identical; ICC bytes identical; `dpi == Some(360.0)`.
  - `tiff8_gray_roundtrip`.
  - `tiff_meta_written_and_omitted`: with meta → XMP contains `Kodak Gold 200` and the copyright string; with `None` → `meta().xmp.is_none()`.
  - `jpeg_has_icc_and_dimensions`: decode with `zune-jpeg` → 70×130, ICC chunk equals input bytes.
  - `jpeg_to_memory`: `write_jpeg(Vec::new(), …)` returns bytes that decode.
  - `jpeg_exif_has_model_and_copyright`.
  - `xmp_escapes_markup`: copyright `A & B <c>` → packet contains `A &amp; B &lt;c&gt;`.
- [ ] **Step 2:** Write tests (`meta.rs`) with the real filename shapes:
  - `"22 - Kodak Kodachrome 200 - Minolta - Agonda Nico_2"` → roll `22`, film `Kodak Kodachrome 200`, camera `Minolta`, location `Agonda Nico`, frame 2.
  - `"S3 - 2 - Kodak 200 - Minolta - Whitefield - Bardedas_25"` → roll `S3 - 2`, film `Kodak 200`, camera `Minolta`, location `Whitefield - Bardedas`, frame 25.
  - `"14 - Kepler 400 - Pestwich - Flower Soup 2_19"` → roll `14`, film `Kepler 400`, camera `Pestwich`, location `Flower Soup 2`, frame 19 (a known wrong guess; the test documents the rule).
  - `"Pokhara Red Soup_34"` → only frame 34.
  - `"BAD"` → `FilenameGuess::default()`.
- [ ] **Step 3:** Run `cargo test -p pe-io --test write --test meta` → FAIL. **Step 4:** Implement (`tiff` crate encoder; `jpeg-encoder`). **Step 5:** Run → PASS. Commit: `feat(io): TIFF/JPEG writers, export metadata, filename parsing`.

---

### Task 11: Resize and export (`pe-engine`)

**Files:**
- Create: `crates/pe-engine/src/{resize.rs,export.rs}`
- Test: `crates/pe-engine/tests/export.rs`

**Interfaces:**
- Consumes: `Renderer::working_rows`, `FromWorking`, `quantize_*`, `TiffWriter`, `write_jpeg`, `ExportMeta`.
- Produces:
```rust
/// Streaming separable Lanczos-3 in linear light. Feed source rows in order; finished rows come out in order.
pub struct Resizer { /* */ }
impl Resizer {
    pub fn new(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32, channels: u8) -> Result<Self, EngineError>;   // BadExportSize if any side is 0
    pub fn push_row(&mut self, row: &[f32], emit: &mut dyn FnMut(&[f32]));
    pub fn finish(&mut self, emit: &mut dyn FnMut(&[f32]));
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] pub enum ExportFormat { Tiff { sixteen_bit: bool, lzw: bool }, Jpeg { quality: u8 } }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] pub enum ExportSize { Original, LongEdgePx(u32), Print { long_edge_mm: f32, ppi: f32 } }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] pub enum OutputProfile { Source, Srgb, AdobeRgb, ProPhoto, DisplayP3, GrayGamma22,
    Custom { name: String, icc_base64: String } }   // by value, so presets work on the other computer
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSpec { pub format: ExportFormat, pub size: ExportSize, pub profile: OutputProfile }   // no personal details: presets store this
/// The one gate for export sizes (R2-M3). Everything downstream takes a `ResolvedExport`, never a raw `ExportSpec`.
pub struct ResolvedExport { pub width: u32, pub height: u32, pub out_channels: u8,
    pub whole_image_bytes: Option<u64> }   // Some for JPEG, which is encoded from one buffer
pub fn validate_spec(spec: &ExportSpec) -> Result<(), EngineError>;            // the spec on its own: used for presets
pub fn resolve_export(spec: &ExportSpec, src_w: u32, src_h: u32, src_channels: u8) -> Result<ResolvedExport, EngineError>;
pub fn output_pixels(spec: &ExportSize, w: u32, h: u32) -> Result<(u32, u32), EngineError>;
pub fn resolve_output_profile(spec: &ExportSpec, scan: &Scan, doc: &EditDoc) -> Result<IccProfile, EngineError>;
/// `renderer` is built on `scan.level0_only()`: an export holds level 0 and nothing else (R2-B4).
pub fn export(renderer: &Renderer, scan: &Scan, doc: &EditDoc, spec: &ExportSpec,
    meta: Option<&ExportMeta>, dest: &Path, mem: &Arc<ScanMemory>, p: &Progress) -> Result<(), EngineError>;
// new EngineError variants:
//   #[error("That would overwrite your original scan. Choose a different name or folder.")] WouldOverwriteScan
//   #[error("Couldn't save to {0}. Check the disk has space and the folder can be written to.")] SaveFailed(PathBuf)
//   #[error("That export size can't be used: {0}.")] BadExportSize(String)
```
- `output_pixels`: `Original` → unchanged; `LongEdgePx(n)` → long side `n`, other side rounded; `Print` → long side `round(long_edge_mm / 25.4 × ppi)`.
- **Export sizes are validated before any work starts *(R2-M3)*.** The limits on files that are read (Task 3) say nothing about a size the user, or a preset file, asks for. `resolve_export` is called by the dialog (for the live size readout), when an export is queued, and again as the first thing `export` does, before a temporary file is created and before the destination is touched. It returns `BadExportSize` with a plain reason unless all of these hold:
  - `LongEdgePx(n)`: `1 ≤ n ≤ MAX_SIDE`. `Print`: `long_edge_mm` and `ppi` are finite, `0 < long_edge_mm ≤ 5,000` and `0 < ppi ≤ 10,000`. JPEG quality is 1..=100. (`validate_spec` checks exactly this group, with no image, and is what preset loading uses.)
  - both resulting sides are at least 1 (an extreme aspect ratio whose short side would round to 0 is refused, not rounded up) and at most `MAX_SIDE`; `width × height ≤ MAX_PIXELS`; all arithmetic is checked and done in `f64`/`u64` before narrowing;
  - JPEG: each side at most 65,535 (the format's limit).

  `Resizer::new` and the writers accept only sizes that have passed this gate, and still return an error rather than panic if handed a zero.
- **Memory for an export *(R2-M3, R2-B4)*.** TIFF export streams row bands and needs no whole-image buffer. JPEG export holds the whole 8-bit image in one buffer (Task 10); `export` reserves `whole_image_bytes` in the `ScanMemory` ledger **before** allocating it, and returns `TooLarge` if the ledger refuses, with the text "This JPEG would need <n> MB. Choose a smaller size, or export a TIFF." The resizer's own row window is bounded by the output width and the kernel (a few megabytes at most) and is allocated with `try_reserve_exact`.
- `resolve_output_profile`: JPEG → always sRGB. TIFF `Source` → the embedded profile if any; otherwise Adobe RGB (colour) or Gray Gamma 2.2 (grey). A grey scan with an RGB choice exports as neutral RGB; an RGB scan with `GrayGamma22` is an error (B&W conversion arrives in stage 2).
- **Temporary file *(B3)*.** `export` writes to a temporary file of its own in the destination folder, named `.<dest file name>.<16 random hex digits>.part`, created with `OpenOptions::create_new(true)` (a name clash retries with new digits) and held open for the whole export. When the last row is written the file is flushed, synced, closed and renamed over `dest`. On any error or cancel `export` deletes **that file only**. It never opens, overwrites or deletes any other `.part` file, including one left by an earlier crash or made by another program. Row bands of 64 rows are rendered in parallel and written in order.
- **Existing destination.** An existing `dest` is replaced by the final rename and stays complete and readable until that moment; the dialog has already asked the user to confirm the replacement (Task 16). Two exports that name the same destination each write their own temporary file and each rename a complete file into place: the later rename wins and no reader ever sees a partial file. The app itself runs one export at a time (Task 16), so in the app the order is the order the user asked for.
- **Protecting the original *(B3; explanation corrected after the round 2 review)*.** The exported pixels only ever go into the temporary file, which `create_new` guarantees is a new file, so nothing is ever written *through* the destination path. The last step is a rename of the temporary file onto `dest`. A rename replaces the **directory entry** named `dest`; it does not write to whatever that entry pointed at. So if `dest` is a symbolic link or a hard link to the scan, the rename replaces the link and the scan's own entry and bytes are untouched (the round 2 reviewer confirmed this on macOS, and `link_at_destination_does_not_reach_the_scan` pins it on both systems). The original can therefore be destroyed in exactly one way: `dest` resolving to **the scan's own directory entry**. That is prevented as follows:
  1. before writing anything, if `dest` exists and is the same file as `scan.path` by file identity (`same_file::is_same_file`: volume + file index on Windows, device + inode elsewhere), return `WouldOverwriteScan`. Comparing path text is not enough (mapped drives, UNC paths, junctions, case, accent forms). This also refuses a link to the scan, which is harmless to the scan but is never what the user meant. A `dest` that does not exist cannot be the scan;
  2. the same check is repeated immediately before the rename;
  3. on Windows the scan is also held open for the length of the export with read sharing only (no delete sharing), so the operating system itself refuses a rename over it.

  **Supported assumption, stated plainly:** while an export runs, no other program is renaming or replacing the scan file, the destination file, or the folders that contain them. Under that assumption the checks above are complete. If another program does rearrange those names between check 2 and the rename so that `dest` comes to name the scan's own entry, the scan can be replaced on macOS (Windows is covered by step 3). No timing figure is claimed for that case; it is outside what the app defends against and is listed under known limits.
- Resolution tag: `Print` writes its `ppi`; otherwise the scan's own `dpi` is carried over.
- `Resizer`: when source and destination sizes are equal it is a straight copy; kernel weights are normalised per output pixel so a flat field stays flat.

- [ ] **Step 1:** Write tests:
  - `resize_identity_is_exact`; `resize_keeps_flat_field_flat` (constant 0.37 in, every output 0.37 ±1e-5, for 1000×700 → 333×233 and → 1500×1050); `resize_emits_exact_row_count`.
  - `output_pixels_values`: `Print { 200.0, 360.0 }` on 6000×4000 → (2835, 1890); `LongEdgePx(2048)` on 4500×3000 → (2048, 1365); `Original` unchanged.
  - `resizer_keeps_overshoot` *(M3)*: a 64×8 row pattern that steps from 0.0 to 1.0, enlarged to 200 wide → the output contains a value below −0.01 and a value above 1.01 (Lanczos ringing; a clamping resizer would fail). This checks the resizer on its own; that the colour conversion itself keeps out-of-range values is Task 5 `working_space_keeps_out_of_range_values`.
  - `export_tiff16_matches_source` *(M3)*: 16-bit Adobe RGB pattern fixture, `Original`, `Source`. Judged **per channel**: a channel whose source value is at or above the near-black threshold equals the source ±1 of 65535, whatever the other channels of that pixel are; a channel below the threshold is within the near-black bound. Threshold and bound are the measured values from Task 5 step 5 (expected to be no more than 514 and ±64; the test names them as constants with the measurement beside them). In addition every channel, bright or dark, is within 4e-5 of the source in linear light. The embedded ICC is Adobe RGB.
  - `export_keeps_8bit_source_precision`: 8-bit sRGB fixture → 16-bit TIFF values equal `source × 257` ±2.
  - `export_respects_rotation`: one clockwise turn → output dimensions swapped and corner pixels match `source_of`.
  - `export_jpeg_is_srgb`: Adobe RGB fixture → JPEG ICC describes sRGB.
  - `untagged_grey_exports_gray_gamma22`; `raw_colour_source_exports_adobe_rgb`.
  - `refuses_to_overwrite_scan`: `dest == scan.path`, the same path in different case, and a path reaching the scan through a directory symlink or junction (skip that case where the OS refuses to create one) → `Err(WouldOverwriteScan)`; the scan's bytes are unchanged.
  - `failed_export_leaves_no_partial_file` (Review Focus 3): destination folder does not exist → `Err(SaveFailed)`; cancel mid-export → `Err(Cancelled)`, `dest` does not exist and the folder holds no `*.part` file.
  - `concurrent_exports_to_one_destination` (Review Focus 8): two threads export different documents (0 and 1 quarter turns) to the same `dest` at once → both return `Ok`; `dest` reads back as a complete, valid TIFF equal to one of the two; no `*.part` file remains.
  - `cancel_removes_only_its_own_temp` (Review Focus 8): with a file `dest.part` and a file `.dest.0123456789abcdef.part` already in the folder (each holding known bytes), start an export and cancel it → both pre-existing files are present with their bytes unchanged.
  - `failed_export_keeps_the_existing_destination`: `dest` already holds a valid TIFF; cancel a new export to it → `dest`'s bytes are unchanged.
  - `link_at_destination_does_not_reach_the_scan`: with a test hook placed after the second identity check, make `dest` a symbolic link to the scan (then, separately, a hard link) → whatever `export` returns, the scan's own path still exists and its bytes are unchanged. (Skipped where the OS refuses to create the link.)
  - `export_size_validation` (Review Focus 18): `LongEdgePx(0)`; `LongEdgePx(MAX_SIDE + 1)`; `Print` with `long_edge_mm` of 0, −10, NaN and infinity, and the same for `ppi`; `LongEdgePx(100)` on a 23,651×3 source (short side rounds to 0); `LongEdgePx(100_000)` on a square source (over `MAX_PIXELS`); JPEG with a 70,000 px long edge; JPEG quality 0 and 101 → each `Err(BadExportSize)`, returned by `resolve_export` and by `export`, with no temporary file created and an existing `dest` left byte-for-byte unchanged. `Resizer::new` with a zero side → `Err`.
  - `oversized_jpeg_is_refused_before_allocation` (Review Focus 18): a 64×64 source, JPEG at `LongEdgePx(20_000)` (1.2 GB), with a `ScanMemory` budget of 64 MiB → `Err(TooLarge)`; `mem.used()` never rose; no temporary file; `dest` untouched. The same spec as TIFF succeeds in streaming (asserted on a smaller size, 4,000 px, to keep the test quick).
  - `scan_swapped_in_before_rename_is_refused`: with a test hook that runs a closure just before the second identity check, replace `dest` with a hard link to the scan → `Err(WouldOverwriteScan)`; the scan's bytes are unchanged and the temporary file is gone. Windows-only addition: with the hook placed *after* the second check, the rename fails and the scan's bytes are unchanged.
  - `export_to_unicode_path` (Review Focus 2): dest `tmp/Søup — Copy (2)/été_1.tif` → file exists and reads back.
  - `cyanoneg_shape`: `Tiff { sixteen_bit: true, lzw: false }`, `Srgb`, `Print { 200.0, 360.0 }` → 16-bit, ICC sRGB, `dpi == Some(360.0)`, long side 2835.
- [ ] **Step 2:** Run `cargo test -p pe-engine --test export` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(engine): streaming resize and export`.

---

### Task 12: Sidecar (`pe-sidecar`)

**Files:**
- Create: `crates/pe-sidecar/src/{lib.rs,format.rs,store.rs,migrate.rs}`
- Test: `crates/pe-sidecar/tests/sidecar.rs`

**Interfaces:**
- Consumes: `pe_engine::{EditDoc, Fingerprint}`, `pe_io::ExportMeta`, `pe_color::IccProfile` (to validate a stored custom profile).
- *Superseded in part (13 November): the file is now format 2, which stores each custom profile once in a `profiles` table. The in-memory shape below is unchanged. See handover decision 19.*
- Produces:
```rust
pub const FORMAT_VERSION: u32 = 1;
#[derive(Clone, PartialEq, Serialize, Deserialize)] pub struct Version { pub name: String, pub doc: EditDoc }
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Sidecar { pub format_version: u32, pub fingerprint: Fingerprint,
    /// The scan's modified time and whole-file hash, recorded by the first save and kept up to date (Task 14).
    /// Optional in the format so that a file without them still loads; the app then treats it as unconfirmed.
    #[serde(default)] pub scan_modified_ms: Option<i64>, #[serde(default)] pub scan_full_hash: Option<String>,
    /// Rises with every save within one `lineage`, across openings. Used to choose between a sidecar beside
    /// the scan and one in the fallback folder **only when they have the same lineage** (R2-M1).
    #[serde(default)] pub save_count: u64,
    /// A random id given to a set of edits when it is first created (and again by *Start again*) and copied
    /// into every later save. Two sidecars are only compared by `save_count` if this is equal and not empty.
    #[serde(default)] pub lineage: String,
    /// Lineages this set of edits replaced (*Start again* appends the one it replaces). Lets a sidecar in the
    /// fallback folder say that it supersedes an older one left beside the scan in a folder that cannot be written.
    #[serde(default)] pub supersedes: Vec<String>,
    pub versions: Vec<Version>, pub current: usize, pub export_meta: ExportMeta }
impl Sidecar {
    pub fn new(fingerprint: Fingerprint, doc: EditDoc) -> Self;   // one version named "Version 1"; a new random `lineage`
    /// The rules every sidecar must satisfy; `load` applies it before returning anything (B5).
    pub fn validate(&self) -> Result<(), SidecarError>;
    pub fn add_version(&mut self, name: &str) -> usize;           // copy of current; becomes current
    pub fn rename_version(&mut self, i: usize, name: &str);
    pub fn delete_version(&mut self, i: usize) -> Result<(), SidecarError>;  // refuses the last one
    pub fn current_doc(&self) -> &EditDoc;
}
pub fn sidecar_path(scan: &Path) -> PathBuf;                      // "<scan filename>.pedit"
/// Named from the scan's path **and** its fingerprint, so it belongs to one file in one place (R2-M1).
pub fn fallback_path(data_dir: &Path, scan: &Path, fp: &Fingerprint) -> PathBuf;
pub enum Loaded { Ok(Sidecar), RecoveredFromBackup(Sidecar) }
pub fn load(path: &Path) -> Result<Loaded, SidecarError>;
/// Reads and validates the file at `path` **only**. Never falls back to the backup. This is what `save` uses
/// to decide whether the main file may be copied into the backup.
pub fn load_main_only(path: &Path) -> Result<Sidecar, SidecarError>;
/// Renames an existing sidecar to `<path>.replaced` (or `.replaced.2`, `.replaced.3`, … if taken), and its
/// `.bak`, if any, to the same name plus `.bak`. Never deletes. Used by the writer for a fallback file once a
/// save has succeeded beside the scan (Task 14). It is **not** used on the file a save is about to replace:
/// that is handled inside `save` (step `KeepAside`), which never leaves the destination empty.
pub fn set_aside(path: &Path) -> std::io::Result<Option<PathBuf>>;   // None if there was nothing to set aside
pub fn save(path: &Path, sidecar: &Sidecar, preview_jpeg: Option<&[u8]>) -> Result<(), SidecarError>;
pub fn load_preview(path: &Path) -> Option<Vec<u8>>;
pub const MAX_EDIT_JSON_BYTES: u64 = 16 << 20;   pub const MAX_PREVIEW_BYTES: u64 = 4 << 20;
pub const MAX_ZIP_ENTRIES: usize = 100_000;      // room for stage 4's heal patches
/// The steps of `save`, in order, for fault-injection tests (B2).
#[doc(hidden)] #[derive(Clone, Copy, Debug, PartialEq)]
pub enum SaveStep { WriteTemp, KeepAside, CopyBackup, ReplaceBackup, ReplaceMain }
#[doc(hidden)] pub fn save_failing_at(path: &Path, sidecar: &Sidecar, preview_jpeg: Option<&[u8]>,
    fail_at: SaveStep) -> Result<(), SidecarError>;   // behaves as `save`, but the named step fails
pub fn find_orphan(folder: &Path, fp: &Fingerprint) -> Option<PathBuf>;
pub fn matches(sidecar: &Sidecar, fp: &Fingerprint) -> bool;
#[derive(Debug, thiserror::Error)] pub enum SidecarError {
    #[error("These edits were made by a newer version of PhotoEditor. Update the app to open them.")] TooNew,
    #[error("The edits file is damaged and no backup could be read.")] Corrupt,
    #[error("A photo must keep at least one version.")] LastVersion,
    #[error(transparent)] Os(#[from] std::io::Error) }
```
- Container: a zip holding `edit.json`, an empty `heals/` directory entry (reserved for stage 4), and `preview.jpg` when given.
- **`save` *(B2, B3)*.** The rule: at every instant, and after a failure at any step, at least one of `<path>` and `<path>.bak` is a sidecar that loads and validates, provided one was before the save began. The current file is never moved out of the way, and a file that does not validate is never copied into the backup.
  0. Look at what is there: `load_main_only(path)`. `TooNew` → return `Err(TooNew)` and write nothing: a file from a newer version is never replaced. An I/O error other than "not found" → return it and write nothing: a file that cannot be read is never replaced. "Not found", or invalid content, → go on, remembering what was found for the next steps.
  1. `WriteTemp`: write the new sidecar to a temporary file of this save's own, `<path>.<16 random hex digits>.tmp`, created with `create_new(true)`; flush and sync.
  2. `KeepAside`: if step 0 found a main file that is **not a continuation of what is being written** (its content is invalid, or it is valid but its `lineage` differs from the new sidecar's), keep it, in two separate parts:
     - *The main file:* **copy** it to `<path>.replaced` (`.replaced.2`, … if taken; `create_new`, flush and sync). If an existing `<path>.replaced*` file already has the same length and blake3 as the main file, no new copy is made, so a save that is retried after failing later on does not leave a row of identical copies. The main file itself stays in place until step 5 replaces it, so the destination is never empty.
     - *The backup (R3-B1):* **`<path>.bak` is never moved, renamed or deleted by this step, whatever its lineage.** If it loads, validates and is of a different lineage from the new sidecar (it belongs to the edits being left behind), it is **copied** to the kept copy's name plus `.bak` (`create_new`, flush and sync; an existing file there with the same length and blake3 is reused, not copied again). The original stays at `<path>.bak`. The reason: when the main file is damaged, `<path>.bak` is the only copy that `load(path)` can recover, and it must stay recoverable until the new main file has been committed by step 5, whichever lineage is being saved. A backup of the same lineage, or one that cannot be read or validated, is not copied.

       After a successful save of a new lineage, `<path>.bak` therefore still holds the abandoned lineage for one save. The next save of the new lineage finds a valid main file of its own lineage, and steps 3 and 4 replace that backup in the ordinary way; its content is by then also in `.replaced.bak`. (If the new main file were damaged inside that window, `load` would recover the abandoned edits, and they would go through the same "is this still the same scan?" check as any other edits.)

     Then skip steps 3 and 4: an abandoned or damaged main file must not become the backup of the new one. This is how *Start again* (a new lineage, Task 14) and a damaged file are preserved, without any instruction travelling with the request: the second save of the new lineage finds its own lineage at the destination and this step does nothing.
  3. `CopyBackup`: **only if step 0 found a valid main file of the same lineage**, that is, only if the main file itself exists, loads and validates (it reads `edit.json` and the zip directory, not the heal patches). `load` must not be used for this decision: `load` succeeds by falling back to the backup, which says nothing about the main file. If it succeeds, copy it to `<path>.bak.<16 random hex digits>.tmp` (also `create_new`), flush and sync. If `<path>` is missing, unreadable or invalid, this step and the next are skipped and `<path>.bak` is left exactly as it is. This is the case straight after a recovery from the backup: the damaged main file must not replace the only good copy.
  4. `ReplaceBackup`: rename that copy over `<path>.bak`.
  5. `ReplaceMain`: rename the temporary file from step 1 over `<path>`.

  Both renames are plain replacing renames (`std::fs::rename`: `rename(2)` on macOS, `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` on Windows), which either replace the destination or leave it as it was. **`ReplaceFileW` is not used**: its documented failure modes include one in which the replaced file has already been moved away, which would break the rule above. On macOS the containing folder is synced after step 5.

  State after a failure at each step (each is pinned by `fault_at_every_step_never_loses_the_last_good_copy`): steps 1, 3 and 4 → both files exactly as before; step 2 → both files exactly as before (the step only ever adds copies under `.replaced*` names); step 5 → `<path>` as before, and `<path>.bak` either as before or, if `<path>` was a valid file of the same lineage, an identical copy of it. In every case the previous content still loads. On failure `save` deletes the temporary files it created in this call, no others, and returns the error.

  Steps that fail with a sharing violation or access denied (OneDrive or antivirus holding the file) are retried up to 5 times, 100 ms apart, before counting as failed.

  Only one save per sidecar path runs at a time; that is guaranteed by the caller's single writer (Task 14) and does not rely on the temporary names, which are unique only so that a leftover from a crash, or a file belonging to something else, is never reused or deleted. `load` removes this sidecar's own leftover `<path>.*.tmp` files when they are more than a day old.
- **`load` *(B5)*, in this order:**
  1. Read the main file. A sharing violation or access-denied error is retried up to 5 times, 100 ms apart (the same rule as `save`). If it still cannot be read, or any other I/O error occurs, return `Err(Os)`. **The backup is not tried:** a file that exists but cannot be read may be newer than its backup, and the caller must not treat it as missing or damaged. The one exception is a main file that **does not exist**: if `<path>.bak` exists, go straight to the backup attempt in step 3 (a main file lost to a sync conflict or a deletion, with its backup intact, is recovered, not opened as a fresh photo); if there is no backup either, return `Err(Os)` of kind not-found, which callers treat as "no sidecar".
  2. Read `format_version` with a minimal parse of `edit.json` (that one field, nothing else). If it is greater than `FORMAT_VERSION`, return `Err(TooNew)`. **The backup is not tried:** a newer file must never be bypassed in favour of an older one.
  3. Fully read and validate. If the content is invalid (below), try `<path>.bak` by the same three steps: valid → `RecoveredFromBackup`; `TooNew` → `Err(TooNew)`; anything else → `Err(Corrupt)`.

  `load_main_only` is steps 1 to 3 without the backup. Older versions go through `migrate::upgrade(serde_json::Value, from) -> Value` (an identity for v1, with the dispatch in place). "Invalid" means any of:
  - the zip directory lists more than `MAX_ZIP_ENTRIES` entries; `edit.json` is missing, declares an uncompressed size above `MAX_EDIT_JSON_BYTES`, or yields more than that when read (it is read through `Read::take(MAX_EDIT_JSON_BYTES + 1)`, so a lying header cannot cause a large allocation). Entries other than `edit.json` and `preview.jpg` are not read in stage 1;
  - the JSON does not deserialise;
  - `Sidecar::validate` fails: `versions` is empty or longer than 1,000; `current >= versions.len()`; a version name is empty or longer than 200 characters; any `geometry.quarter_turns > 3`; a `Custom` input profile whose base64 does not decode, exceeds 16 MiB decoded, or is not accepted by `IccProfile::from_bytes`.

  Deserialising is therefore never enough on its own: nothing outside this crate can obtain a `Sidecar` from disk that breaks these rules.
- `load_preview` returns `None` if `preview.jpg` declares or yields more than `MAX_PREVIEW_BYTES`. The decoder that later reads those bytes checks the JPEG header and refuses anything over 2048 px on a side before decoding (Task 15).
- `find_orphan`: a `*.pedit` in `folder` whose scan (the name without `.pedit`) does not exist and whose stored fingerprint equals `fp`.

- [ ] **Step 1:** Write tests:
  - `roundtrip_with_preview`: save then load → equal `Sidecar`; `load_preview` returns the same bytes.
  - `path_is_scan_name_plus_pedit`: `a/Roll 14_19.tif` → `a/Roll 14_19.tif.pedit`.
  - `sidecar_path_handles_unicode_and_parens` (Review Focus 2): `10 - Fujichrome Provia - RR_14 - Copy (2).tif` and `Søup — été.tif` save and load.
  - `second_save_creates_bak`: after two saves `.bak` holds the first.
  - `corrupt_main_recovers_from_bak`: overwrite the main file with garbage → `RecoveredFromBackup` with the first save's content.
  - `corrupt_without_bak_is_error`: → `Err(Corrupt)`.
  - `failed_save_leaves_previous_sidecar_intact` (Review Focus 3): after one good save, `save_failing_at(…, WriteTemp)` → `Err`; `load` still returns the first content as `Loaded::Ok` (not recovered from backup). Windows-only second case: hold the sidecar open with no sharing; `save` → `Err`, content intact, and no `*.tmp` file of this sidecar remains.
  - `save_after_recovery_keeps_the_good_backup` (Review Focus 7): save A, save B (so `.bak` holds A); overwrite the main file with garbage; `load` → `RecoveredFromBackup(A)`. Then `save_failing_at(C, ReplaceMain)` → `Err`; `.bak` still holds A byte for byte and `load` still returns `RecoveredFromBackup(A)`. Then a normal `save(C)` → `load` returns `Ok(C)` and `.bak` still holds A (the garbage was never promoted).
  - `fault_at_every_step_never_loses_the_last_good_copy` (Review Focus 7): for each `SaveStep`, from each of five starting states (no sidecar; valid main with valid backup; garbage main with valid backup; valid main and backup of **another lineage**; garbage main with a valid backup of **another lineage**, *R3-B1*): `save_failing_at` → `Err`; `load` returns exactly what it returned before the attempt (the same content, or the same kind of error); no `*.tmp` file remains; a following normal `save` succeeds and `load` returns the new content.
  - `foreign_tmp_files_are_left_alone`: files `<path>.tmp` and `<path>.bak.tmp` holding known bytes exist before a save → the save succeeds and both files are unchanged.
  - `oversized_sidecar_entries_are_refused` (Review Focus 10): a zip whose `edit.json` is 17 MiB of spaces around valid JSON (a few KB compressed) → `Err(Corrupt)` with no backup, and the read stops at the limit; a zip whose directory lists 100,001 entries → `Err(Corrupt)`; a 5 MiB `preview.jpg` → `load` succeeds and `load_preview` is `None`.
  - `invalid_contents_are_refused`: hand-written `edit.json` files with `versions: []`; with `current: 3` and two versions; with `quarter_turns: 7`; with a `Custom` profile of invalid base64 → each `Err(Corrupt)` when there is no backup, and `RecoveredFromBackup` when a valid backup exists.
  - `old_sidecar_without_scan_stamp_loads`: an `edit.json` lacking `scan_modified_ms`, `scan_full_hash` and `save_count` → loads with `None`, `None` and 0. (The app then treats the missing hash as unconfirmed, Task 14.)
  - `newer_format_is_never_bypassed`: main with `format_version: 999` (and a body this version cannot parse) plus a valid v1 `.bak` → `load` is `Err(TooNew)`, not `RecoveredFromBackup`; `save` to that path → `Err(TooNew)` and the main file's bytes are unchanged.
  - `unreadable_is_not_missing_or_damaged`: Windows: hold the main file open with no sharing; macOS: remove read permission → `load` is `Err(Os)` even though a valid `.bak` exists; `save` → `Err` and both files' bytes are unchanged. Release → `load` returns the main file's content.
  - `fallback_path_depends_on_the_scan_path`: the same fingerprint with two scan paths → two different fallback paths; the same path twice → equal.
  - `set_aside_takes_the_backup_too`: main and `.bak` present → afterwards neither exists under its old name, `<path>.replaced` and `<path>.replaced.bak` hold their bytes, and `load(path)` is "not found".
  - `lost_main_recovers_from_backup`: delete the main file, leaving a valid `.bak` → `load` is `RecoveredFromBackup`; with neither → `Err(Os)` of kind not-found.
  - `other_lineage_is_kept_aside_once`: main and `.bak` of lineage X; `save` a sidecar of lineage Y → `<path>.replaced` and `<path>.replaced.bak` hold X's bytes, `<path>` holds Y, and `<path>.bak` still holds X's backup byte for byte (R3-B1). `save` Y again → no `.replaced.2` and no second `.replaced.bak`; `<path>.bak` now holds the first Y. With a garbage main instead of X → its bytes are in `.replaced`.
  - `recovered_backup_is_not_moved_aside` (B2 again): garbage main with a valid `.bak` of lineage X; `save_failing_at(sidecar of lineage X, ReplaceMain)` → `.bak` is still at `<path>.bak` byte for byte, the garbage is also in `.replaced`, and `load` is still `RecoveredFromBackup`. The same with the fault at `KeepAside`.
  - `retried_save_does_not_multiply_copies`: main and `.bak` of lineage X; `save_failing_at(Y, ReplaceMain)` five times, then `save(Y)` → exactly one `.replaced` file and exactly one `.replaced.bak` file exist.
  - `start_again_over_a_damaged_file_stays_recoverable` (R3-B1, the reviewer's sequence): save A then B in lineage X; overwrite the main file with garbage; `load` → `RecoveredFromBackup(A)`. For a fault at `KeepAside` **after the backup has been copied aside** (a second fault point inside the step), and for a fault at `ReplaceMain`: `save_failing_at(sidecar of lineage Y, …)` → `Err`; `<path>.bak` is unchanged byte for byte and plain `load(path)` is still `RecoveredFromBackup(A)`, with no file renamed by the test. Repeat each failing save three times → still one `.replaced` and one `.replaced.bak`. Then `save(Y)` → `load` is `Ok(Y)`; `.replaced` holds the garbage and `.replaced.bak` holds A. `save(Y2)` → `.bak` holds Y.
  - `same_lineage_is_never_kept_aside`: ten saves of one lineage → no `.replaced` file ever appears.
  - `main_only_does_not_see_the_backup`: garbage main with a valid backup → `load` is `RecoveredFromBackup`, `load_main_only` is `Err`.
  - `set_aside_never_overwrites`: with `<path>.replaced` already present → the sidecar becomes `<path>.replaced.2`; both older files are unchanged; with no sidecar → `Ok(None)`.
  - `versions`: `add_version("B&W")` → 2 versions, current 1, docs equal; editing version 1's doc leaves version 0 unchanged; `delete_version` on the only version → `Err(LastVersion)`.
  - `fingerprint_mismatch_is_reported` (Review Focus 4): `matches` is false when `sample_hash` differs.
  - `orphan_is_found_by_fingerprint`: sidecar for `old.tif` (no such file), scan now `new.tif` with the same fingerprint → `find_orphan` returns the old sidecar path; returns `None` when `old.tif` still exists.
- [ ] **Step 2:** Run `cargo test -p pe-sidecar` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(sidecar): versioned sidecar with atomic save and backup`.

---

### Task 13a: View maths, worker and app folders (`pe-app`)

**Files:**
- Create: `crates/pe-app/src/{worker.rs,dirs.rs}`, `crates/pe-app/src/view/transform.rs`
- Test: inline `#[cfg(test)]`

**Interfaces:**
- Consumes: `SourceFile`, `ScanHeader`, `ScanMemory`, `scan_bytes_needed`, `classify`, `resolve_input_profile`, `Linearizer`, `load_scan`, `Renderer`, `TileCache`, `EditDoc`.
- Produces:
```rust
// view/transform.rs — pure maths, no egui types
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewTransform { pub zoom: f32, pub offset: [f32; 2] }   // zoom = physical screen pixels per image pixel; offset = image origin in screen pixels
impl ViewTransform {
    pub fn fit(image: [u32; 2], viewport: [f32; 2]) -> Self;
    pub fn actual_pixels(image: [u32; 2], viewport: [f32; 2]) -> Self;
    pub fn zoom_about(&mut self, cursor: [f32; 2], factor: f32);   // the image point under the cursor stays put
    pub fn pan(&mut self, delta: [f32; 2]);
    pub fn visible_image_rect(&self, viewport: [f32; 2], image: [u32; 2]) -> [u32; 4];  // x0,y0,x1,y1 clamped
    /// Screen rectangle of a tile's inner area. Neighbouring tiles compute a shared edge from the same expression
    /// (`offset + edge_index × TILE × 2^level × zoom`), so the two values are bit-identical and the tiles neither
    /// gap nor overlap. `snap` rounds edges to whole physical pixels (used with nearest filtering, zoom ≥ 1).
    pub fn tile_screen_rect(&self, level: u8, tx: u32, ty: u32, tile_w: u32, tile_h: u32, snap: bool) -> [f32; 4];
    /// Texture coordinates of the inner area of a tile texture that carries a `GUTTER` border (M2).
    pub fn tile_uv_rect(tile_w: u32, tile_h: u32) -> [f32; 4];
}
// worker.rs
pub type PhotoId = u64;   // the token of the Load that opened the photo
pub struct LoadedPhoto { pub photo: PhotoId, pub scan: Scan, pub renderer: Arc<Renderer>, pub doc: EditDoc, pub notice: Option<Notice> /* Task 14 replaces `doc` with `state: PhotoState` and `outcome: OpenOutcome` */ }
pub enum Job {
    /// `unsaved`: edits for this scan that exist only in memory, if any: the save queue's newest unwritten
    /// snapshot, or changes being carried over a reload (Task 14).
    Load { token: u64, path: PathBuf, unsaved: Option<Unsaved> },
    // Tasks 13c, 14, 15 and 16 add: DisplayProfile, Rebuild, VerifyScan, ReadProfile, Thumb, Export. Sidecar saves have their own writer (Task 14).
}
/// What the viewer wants drawn. Holds the renderer weakly: wanting a tile never keeps a photo alive (B6).
pub struct TileRequest { pub generation: u64, pub renderer: Weak<Renderer>, pub doc: Arc<EditDoc>, pub display: IccProfile }
pub enum Done {
    LoadProgress { token: u64, fraction: f32 },
    Loaded { token: u64, result: Result<LoadedPhoto, String> },
    /// The memory ledger has refused this load. `Session` drops the outgoing photo, which is frozen and
    /// already saved (Task 14); the load is waiting on the ledger, not on a reply to this message (R2-B4).
    NeedsMemory { token: u64, needed_bytes: u64 },
}
pub const MAX_TILES_IN_FLIGHT: usize = 32;   // being rendered + finished and waiting to be taken
#[doc(hidden)] #[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct WorkerStats { pub tiles_rendered: u64, pub tiles_skipped: u64 }
pub struct Worker { /* rayon pool + channels; holds the app-wide Arc<TileCache> */ }
impl Worker {
    /// `store` is added in Task 14 (it is what `PhotoState::open` reads sidecars through, on the worker).
    pub fn new(cache: Arc<TileCache>, mem: Arc<ScanMemory>, wake: impl Fn() + Send + Sync + 'static) -> Self;  // `wake` requests a repaint
    pub fn submit(&self, job: Job);   pub fn poll(&self) -> Vec<Done>;   pub fn cancel_load(&self);
    /// Replaces the whole wanted list. Tiles no longer wanted are dropped before they run; a tile already
    /// being rendered, or finished and waiting, for the same generation is not started again.
    pub fn want_tiles(&self, request: &TileRequest, ids: &[TileId]);
    /// Up to `max` finished tiles, with their generation. Tiles not taken stay counted against MAX_TILES_IN_FLIGHT.
    pub fn take_tiles(&self, max: usize) -> Vec<(u64, DisplayTile)>;
    #[doc(hidden)] pub fn stats(&self) -> WorkerStats;
}
pub fn is_current(result_generation: u64, current: u64) -> bool;
pub fn accept_load(result_token: u64, current_token: u64) -> bool;
// dirs.rs — replaces the `directories` crate (licence)
pub struct AppDirs { pub config: PathBuf, pub cache: PathBuf, pub data: PathBuf, pub documents: PathBuf }
pub fn app_dirs() -> AppDirs;
```
- `Job::Load` runs the open order from Task 6 on the worker, through one `SourceFile`: `open` → `stamp` → `header` → `fingerprint` → `classify` → `resolve_input_profile` → `Linearizer` → memory grant (below) → `load_scan` → `Renderer::new(scan, cache)`. The worker does **not** touch the tile cache: `TileCache::set_scan(scan.id)` is called by `Session` at the moment it accepts a finished load and installs the photo (Task 14). Until then the photo on screen keeps its cached tiles, and if the load fails or is cancelled nothing has been thrown away. From then on, late work for the old photo cannot refill the cache. (Task 14 inserts the sidecar between `fingerprint` and `classify`.) Each `Load` has a `token`; results for an older token are dropped.
- **Bounds on background work *(B6)*.** Discarding a stale *result* is not enough: the work must not run, and must not hold memory while it waits.
  - **Tiles are wanted, not queued.** The worker keeps one wanted list, replaced on every `want_tiles` call (the viewer calls it each frame with the visible tiles of the current generation, nearest the centre first). Nothing else is queued, so there is no backlog to go stale. A tile is dispatched to the pool only while fewer than `MAX_TILES_IN_FLIGHT` are in flight, where "in flight" counts tiles being rendered **and** finished tiles not yet taken by `take_tiles`. Finished tiles waiting in memory are therefore capped at 32 (about 34 MB), whatever the upload rate.
  - **A tile is checked again when it starts.** A dispatched tile first upgrades its `Weak<Renderer>` and compares its generation with the worker's current one; if the photo has gone or the generation is old it returns at once and `tiles_skipped` is incremented. It is never rendered and then thrown away.
  - **Wanting a tile does not keep a photo alive.** Only tiles actually being rendered hold an `Arc<Renderer>` (and through it the scan), and only until they finish. When the app drops a photo, its scan is freed as soon as those few finish; the wanted list cannot retain it.
  - **One load at a time.** `submit(Job::Load)` cancels a load in flight, and the new load starts only after the cancelled one has returned and dropped its buffers.
  - **Memory is granted by the ledger, not assumed *(R2-B4)*.** After reading the header the worker knows `scan_bytes_needed` and asks for all of it at once:
    1. `could_ever_fit` is false (the scan is bigger than the whole budget) → the load fails at once with `TooLarge`. The open photo is left alone.
    2. `reserve` succeeds → the load goes ahead with that grant. Having the whole grant before the first allocation means the load can never be refused part-way through.
    3. `reserve` is refused → the worker sends `Done::NeedsMemory` and then **waits on the ledger itself**: it retries `reserve` every 50 ms for up to 5 seconds, and nothing is allocated meanwhile. `Session` reacts to `NeedsMemory` by dropping the outgoing photo (which is frozen and already saved, Task 14) and cancelling its rebuild; the textures already on screen stay until replaced. The load does not take that on trust: memory is free only when the buffers have really been dropped, which is when the ledger falls. If the 5 seconds pass (for example because a running export still holds the previous photo's level 0), the load fails with "There isn't enough memory free to open this photo yet. Try again when the export has finished."

    When a load fails after the previous photo was released, `Session` opens the previous photo again as an ordinary load. If that fails as well, no photo is open and the banner says why. Two large 120 scans (about 370 MB each) fit within the laptop's 2 GiB budget together, so step 3 is only reached with unusually large files or while an export is holding another photo.
- The process-wide memory picture on the 8 GB laptop, worst case: every whole-image buffer together ≤ 2 GiB (enforced by the ledger; about 0.75 GiB for two 120 HDRi RAW files) + tile cache (1 GiB) + textures (256 MiB) + tiles in flight (34 MB) + decoded LZW strips: one large strip in the whole process (≤ 220 MB for a 120 frame; the strip gate, Task 4, *R3-M1*) and up to three small ones (≤ 48 MiB together). Task 17 step 4 measures it.
- `app_dirs`: Windows — `SHGetKnownFolderPath` for RoamingAppData (config, data), LocalAppData (cache) and Documents (which follows OneDrive redirection); macOS — `~/Library/Application Support`, `~/Library/Caches`, `~/Documents`; each with a `PhotoEditor` subfolder.

- [ ] **Step 1:** Write tests:
  - `fit_centres_and_contains`: 4500×3000 in 1200×900 → zoom `0.2667` ±1e-3, image centred.
  - `zoom_about_keeps_cursor_point`: image point under cursor identical before and after, ±0.5 px.
  - `visible_rect_is_clamped`: panned far off → rect within image bounds, possibly empty.
  - `wide_strip_fit`: 23651×3021 in 1920×900 → zoom ≈ 0.0812; `level_for_zoom` picks level 3.
  - `adjacent_tiles_share_an_edge`: at zooms 0.37, 1.0 and 2.5, snapped and unsnapped, the right edge of tile (0,0) equals the left edge of tile (1,0) exactly (bit-identical `f32`), and likewise the bottom and top edges of tiles (0,0) and (0,1).
  - `tiled_sampling_equals_continuous_sampling` *(M2)*: a CPU model of the GPU's bilinear lookup (`sample_bilinear(texels, w, h, u, v)` with clamp-to-edge, test-only) is applied two ways to an 1100×700 pattern image standing for one pyramid level, at texel-to-screen scales 0.51, 0.61 and 0.83 (the viewer only ever minifies a level by between 1× and 2×): (a) to the whole image as one texture; (b) per tile, using gutter-bearing tile textures with `tile_screen_rect(.., snap = false)` and `tile_uv_rect`. For every screen pixel centre, including those on either side of each tile boundary and inside the partial edge tiles (76 px wide, 188 px high), (a) and (b) agree to within 1e-3 of one 8-bit step. The same comparison with the gutter removed must **fail** at the boundary columns (the test asserts this, to prove it can detect a seam).
  - `stale_tile_requests_are_skipped_not_rendered` (Review Focus 11): with the pool paused by a test hook, `want_tiles` for generation 1 (40 tiles), then `want_tiles` for generation 2 (4 tiles), then resume → `stats().tiles_rendered == 4` and no generation-1 tile is returned by `take_tiles`.
  - `duplicate_wants_run_once`: the same four tiles wanted on ten successive calls while they are in flight → `tiles_rendered == 4`.
  - `in_flight_cap_holds`: want 200 tiles and never call `take_tiles` → rendering stops at `MAX_TILES_IN_FLIGHT`; after `take_tiles(8)` exactly 8 more are rendered.
  - `dropping_a_photo_frees_its_scan` (Review Focus 11): want 200 tiles; drop the `LoadedPhoto`; wait for the pool to go idle → `mem.used() == 0`, although the wanted list was never cleared.
  - `second_load_waits_for_the_first_to_stop`: submit `Load` A (a fixture large enough to be mid-read), then `Load` B → a test probe counting live level-0 buffers never reads 2 for loads in progress; A's result is never delivered; B's is.
  - `load_waits_until_memory_is_really_free` (Review Focus 15): a `ScanMemory` budget that holds one fixture but not two; open A; submit `Load` B → `Done::NeedsMemory` arrives; **do not react for 300 ms** → during that time `mem.used()` equals A's bytes exactly (B holds no grant and has allocated nothing) and no `LoadProgress` for B has been seen; then drop A → B loads and is delivered.
  - `scan_bigger_than_the_budget_fails_at_once`: a fixture needing more than the whole budget, with A open → `Loaded { result: Err(_) }` with no `NeedsMemory` sent; A is untouched.
  - `failed_load_does_not_empty_the_cache`: render tiles for A; `Load` a garbage file → A's cached tiles are still hits afterwards (`working_tiles_made` unchanged on re-render).
  - `load_gives_up_if_memory_is_never_freed`: as above but A is never dropped (with the wait shortened to 200 ms by a test hook) → `Loaded { result: Err(_) }` with the memory text; `mem.used()` still equals A's bytes.
  - `tile_in_flight_delays_release_not_correctness`: with one tile for A blocked mid-render, drop A → `mem.used()` stays at A's bytes until the tile finishes, then falls to 0; a load of B waiting on the ledger starts only then.
  - `stale_generation_is_dropped`: `is_current(3, 4) == false`, `is_current(4, 4) == true`.
  - `stale_load_token_is_dropped`: `accept_load(1, 2) == false`, `accept_load(2, 2) == true`.
  - `load_job_roundtrip`: submit `Load` for an untagged sRGB-shaped fixture file, poll until `Loaded` → `Ok`, `notice == Some(AssumedSrgb)`, at least one `LoadProgress` seen.
  - `load_of_garbage_reports_text`: a text file → `Loaded { result: Err(msg) }` where `msg` is the `IoError` sentence.
- [ ] **Step 2:** Run `cargo test -p pe-app` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(app): view maths, background worker, app folders`.

---

### Task 13b: Window and tiled viewer (`pe-app`)

**Files:**
- Create: `crates/pe-app/src/{app.rs,shortcuts.rs}`, `crates/pe-app/src/view/{viewer.rs,gpu_tiles.rs}`
- Modify: `crates/pe-app/src/main.rs`
- Test: inline in `gpu_tiles.rs`

**Interfaces:**
- Consumes: Task 13a; `Renderer::{output_size, tiles_in}`, `Scan::level_for_zoom`, `cache_budget`. Until Task 13c exists the display profile is `IccProfile::srgb()`.
- Produces:
```rust
pub fn texture_budget(total_ram_bytes: u64) -> u64;    // clamp(total / 32, 128 MiB, 1 GiB)
pub trait TextureAlloc { type Handle; fn upload(&mut self, tile: &DisplayTile, linear: bool) -> Self::Handle; }
pub struct GpuTiles<A: TextureAlloc> { /* LRU keyed by (generation, TileId) */ }
impl<A: TextureAlloc> GpuTiles<A> {
    pub fn new(budget_bytes: u64) -> Self;
    pub fn insert(&mut self, generation: u64, tile: DisplayTile, alloc: &mut A, linear: bool);
    pub fn best_for(&self, generation: u64, id: TileId) -> Option<&A::Handle>;   // this generation, else the newest older one
    pub fn retire_older_than(&mut self, generation: u64, id: TileId);            // called when the replacement has arrived
}
```
- The generation number increases whenever the current `EditDoc` or the display profile changes. **Tiles of the previous generation stay on screen until their replacement arrives**, then are freed; otherwise every edit would flash blank.
- Drawing: pick `level_for_zoom`; call `Worker::want_tiles` with the visible tiles that are missing (this replaces last frame's list); while a tile is pending, draw the best older-generation tile, else the nearest coarser tile already uploaded. Each frame takes at most 8 finished tiles (`take_tiles(8)`) and uploads them; the rest stay with the worker, counted against its cap. Textures are drawn with a white tint and alpha 255 so bytes pass through unchanged (Task 1b).
- **Seams *(M2)*.** Every tile texture carries the one-pixel border from Task 9 and is drawn with `tile_uv_rect`, so only the inner area is shown and the border is what linear filtering blends with at the edge. Filter and rectangle: at zoom ≥ 1, nearest filtering and `tile_screen_rect(.., snap = true)`; below 1, linear filtering and `snap = false`, so the mapping from screen position to image position is one affine function across all tiles (snapping each tile separately would scale each by a slightly different amount). Shared edges are bit-identical in both modes, and a rasteriser fills two quads that share an edge exactly without gap or double coverage.
- One app-wide `TileCache` sized by `cache_budget(total RAM)` and one `GpuTiles` sized by `texture_budget`.
- Controls: Open (toolbar button, Ctrl/Cmd+O, drag-and-drop of a `.tif`/`.tiff`); Ctrl/Cmd+0 fit; Ctrl/Cmd+1 100%; Ctrl/Cmd+`+`/`−` and scroll wheel zoom about the cursor; Space-drag and middle-drag pan. Zoom range: fit/4 to 16×.
- A load shows a progress bar and can be cancelled; a failure shows the error text in a dismissible banner and the previous photo stays open (or is reopened, in the rare case it had to be released first: Task 13a, `NeedsMemory`).

- [ ] **Step 1:** Write tests: `texture_budget_values` (8 GiB → 256 MiB; 32 GiB → 1 GiB); `gpu_tiles_evicts_to_budget` (fake `TextureAlloc`); `old_generation_is_served_until_replaced` (`best_for(2, id)` returns the generation-1 handle until generation 2's is inserted, after which `retire_older_than` frees it).
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement `gpu_tiles.rs`; run → PASS.
- [ ] **Step 4:** Implement the window and viewer. Manual check on Windows with `samples/`: `35mm-colour/Few.tif` is sharp at 100% with no visible tile seams at any zoom (check at fit, and while slowly zooming between 30% and 95%, over a smooth area such as sky or film base); `35mm-colour/64_Bit_HDRi_RAW.tif` opens (dark orange); the 23,651 px strip pans and zooms smoothly; a text file renamed `.tif` shows an error banner and the app stays open.
- [ ] **Step 5:** Commit: `feat(app): window and tiled viewer`.

---

### Task 13c: Display profile and notices (`pe-app`)

**Files:**
- Create: `crates/pe-app/src/{display_profile.rs,notices.rs}`
- Modify: `crates/pe-app/src/app.rs`
- Test: inline in `notices.rs`

**Interfaces:**
- Produces:
```rust
/// Which monitor the window is on. UI thread; an in-memory OS query, no file access.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct MonitorId(pub u64);
pub fn current_monitor(frame: &eframe::Frame) -> Option<MonitorId>;
/// Where the profile's bytes come from. `Bytes` is used on macOS, where they must be fetched on the main thread.
pub enum ProfileSource { Monitor(MonitorId), Bytes(Vec<u8>) }
/// Worker only: reads the profile file (Windows) and parses the profile. sRGB when the OS reports none.
pub fn read_display_profile(source: ProfileSource) -> IccProfile;
/// The UI's view of the display profile. Never blocks: `profile()` returns what is cached.
pub struct DisplayProfileState { /* current profile, its monitor, last check, whether a read is in flight */ }
impl DisplayProfileState {
    pub fn new() -> Self;                                   // starts as sRGB
    pub fn profile(&self) -> &IccProfile;
    /// Call every frame. Returns a monitor to read when one is due: the monitor changed, or a second has passed
    /// while focused, and no read is already in flight.
    pub fn tick(&mut self, now: Instant, monitor: Option<MonitorId>, focused: bool) -> Option<MonitorId>;
    /// A finished read. Returns true when the profile really changed (the caller then bumps the generation).
    pub fn on_result(&mut self, monitor: MonitorId, profile: IccProfile) -> bool;
}
pub fn notice_text(n: Notice) -> &'static str;
```
- **No file I/O or profile parsing on the UI thread *(M4)*.** The frame loop only calls `current_monitor` and `DisplayProfileState::tick`, both of which are in-memory. When `tick` returns a monitor the app submits `Job::DisplayProfile { source }`; the worker reads and parses, and replies `Done::DisplayProfile { monitor, profile }`, which goes to `on_result`. Until the first reply the display profile is sRGB; the first read is requested on the first frame, before any photo can be open.
- Windows: `current_monitor` is `MonitorFromWindow` on the window handle (`Frame` implements `HasWindowHandle`). On the worker: `GetICMProfileW` on that monitor's device context gives the profile's path; read the file's bytes; `IccProfile::from_bytes`. When Windows has HDR or Automatic Colour Management switched on, the profile APIs report none and Windows treats the app as sRGB: the sRGB fallback is then **correct**, not a bug to fix.
- macOS: AppKit must be called on the main thread, and `NSScreen.colorSpace.ICCProfileData` is an in-memory copy, not a file read. So on macOS the app fetches those bytes on the UI thread **only when `tick` asks**, and sends `ProfileSource::Bytes` to the worker for parsing. `current_monitor` is the screen's display ID.
- A result whose monitor is no longer the current one is ignored. A result whose profile hash equals the current one changes nothing and does not bump the generation.
- Notice copy (exact): `AssumedSrgb` → "No colour profile in this file. Showing it as sRGB."; `AssumedGrayGamma22` → "No colour profile in this file. Showing it as standard greyscale (gamma 2.2)."; `AssumedLinearAdobeRgb` → "Raw scan with no colour profile. Showing it as Adobe RGB."; `RawNegativeNotConverted` → "This is a raw negative. Converting negatives arrives in a later version; for now it is shown as scanned." Shown as a persistent badge in the top bar. When `EditDoc.film.souped` is true a second badge reads "Souped film".

- [ ] **Step 1:** Write tests, then run → FAIL:
  - `every_notice_has_text` (each variant's text is non-empty and ends with a full stop).
  - `display_profile_is_polled_off_thread_once_a_second` *(M4)*: `tick` at 0 ms with monitor 1 → `Some(1)`; `tick` at 16 ms, 500 ms → `None` (a read is in flight); `on_result(1, srgb)` → `false` (unchanged); `tick` at 900 ms → `None`; at 1,001 ms → `Some(1)`; unfocused at 3,000 ms → `None`.
  - `monitor_change_is_read_at_once`: after a result for monitor 1, `tick` 10 ms later with monitor 2 → `Some(2)`.
  - `result_for_a_monitor_we_left_is_ignored`: request for monitor 1, window moves to 2, `on_result(1, display_p3)` → `false` and `profile()` is unchanged.
  - `changed_profile_reports_true`: `on_result(1, display_p3)` while current is sRGB → `true`, and `profile()` is Display P3.
- [ ] **Step 2:** Implement. Run → PASS.
- [ ] **Step 3:** Manual check on Windows: `35mm-bw/OK.tif` shows the greyscale notice; `64_Bit_HDRi_RAW.tif` shows the raw-negative notice; log the display profile's description at start-up and confirm it names the laptop panel or sRGB. Compare `120-colour/EDITED.tif` in the app and in Photoshop side by side: colours match.
- [ ] **Step 4:** Commit: `feat(app): display colour profile and notices`.

---

### Task 14: Film setup, rotation, undo, versions, autosave (`pe-app`)

**Files:**
- Create: `crates/pe-app/src/{session.rs,photo_state.rs,autosave.rs,save_queue.rs,disk_writer.rs,versions.rs}`, `crates/pe-app/src/panels/film_setup.rs`, `crates/pe-app/src/export/folder_memory.rs`
- Modify: `crates/pe-app/src/{app.rs,shortcuts.rs,worker.rs}`
- Test: inline in `autosave.rs`, `save_queue.rs`, `photo_state.rs`, `folder_memory.rs`; `crates/pe-app/tests/persistence.rs` (the first milestone's end-to-end tests: a real `Session`, real files in a temp folder, no window)

**Interfaces:**
- Consumes: `History<EditDoc>`, `Sidecar`, `sidecar::{load, load_main_only, save, sidecar_path, fallback_path, find_orphan}`, `classify`, `Geometry`, `SourceStamp`, `hash_source`, `build_reduced`, `render_preview`, `write_jpeg`, `PhotoId`, `Worker`, `TileCache`, `ScanMemory`.
- Produces:
```rust
// photo_state.rs
/// Whether the stored edits may be trusted to belong to this scan. R2-B5.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScanMatch { Trusted, Checking, Unconfirmed(Doubt) }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Doubt { FingerprintDiffers, HashDiffers, NoBaseline, CouldNotCheck,   // answered by Keep edits / Start again
    EditsDamaged,            // answered by Start again
    OrphanOffered,           // answered by Use them / Ignore
    SourceChangedSinceOpen,  // answered by Reload
    CarriedOver }            // answered by Keep my changes / Discard them
/// Edits that exist only in memory, handed to `open`.
pub struct Unsaved { pub sidecar: Sidecar,
    /// false: the save queue owns this snapshot and will write it. true: it was carried over a *Reload* and
    /// nobody else has it.
    pub carried: bool }
/// Where the worker reads sidecars from. The real one calls `pe_sidecar`; tests count the calls.
pub trait EditsStore: Send + Sync { fn load(&self, path: &Path) -> Result<Loaded, SidecarError>;
    fn find_orphan(&self, folder: &Path, fp: &Fingerprint) -> Option<PathBuf>; }
/// What `open` found at one location.
pub enum Found { Missing, Valid { sidecar: Sidecar, recovered: bool }, TooNew, Unreadable(String), Damaged }
/// Pure: which stored edits to use, given what is beside the scan and what is in the fallback folder.
pub enum Chosen { Nothing, Use { sidecar: Sidecar, from_fallback: bool, recovered: bool, other_ignored: bool },
    NewerApp, Unreadable(String), DamagedNoBackup }
pub fn choose_edits(beside_scan: Found, fallback: Found) -> Chosen;
pub struct PhotoState { pub photo: PhotoId, pub scan_path: PathBuf, pub source: SourceStamp,
    pub last_saved: Sidecar,           // what is on disk as far as this opening knows; see "Opening"
    pub saved_to: Option<PathBuf>,     // known only after this opening's first acknowledged save, or a load from disk
    pub histories: Vec<History<EditDoc>>,
    /// Goes up by one on every change that must reach disk: edit, undo, redo, add / rename / delete / switch
    /// version, export details, and a `resolve` that changes what must be written. Only ever compared with
    /// revisions of the same `PhotoId` (R2-B2).
    pub revision: u64,
    pub saved_revision: u64,           // newest revision of this PhotoId known to be on disk
    pub scan_match: ScanMatch, pub read_only: bool }
impl PhotoState {
    pub fn dirty(&self) -> bool;                                   // revision != saved_revision
    /// True only when `scan_match == Trusted` and not `read_only`: the one gate for saving and exporting (R2-B5).
    pub fn may_persist(&self) -> bool;
    /// Apply a finished save. Ignored unless `ack.photo == self.photo`, and unless it succeeded with
    /// `ack.revision >= saved_revision` (an older ack changes nothing at all). Then, together: `last_saved` becomes
    /// the sidecar the writer says it wrote (`Saved::written`), `saved_to` its path, `saved_revision` its revision.
    /// Never reads the working document, and never changes `revision` or the histories (R3-B2).
    pub fn acknowledge(&mut self, ack: &SaveAck);
    /// Runs on the worker before the pixels are loaded (it decides the input profile), so it takes header facts.
    pub fn open(photo: PhotoId, scan_path: &Path, header: &ScanHeader, fingerprint: Fingerprint,
        source: SourceStamp, unsaved: Option<Unsaved>, store: &dyn EditsStore, data_dir: &Path,
        folder_default: Option<&FilmSetup>) -> (Self, OpenOutcome);
    /// An owned, complete snapshot for the save queue. Always records the loaded file's modified time
    /// (`source.modified_ms`) in the sidecar; the whole-file hash is added by the writer if not yet known.
    pub fn snapshot(&self, preview: Option<PreviewSource>, fallback_dir: &Path) -> SaveRequest;
    pub fn doc(&self) -> &Arc<EditDoc>;
    pub fn edit(&mut self, f: impl FnOnce(&mut EditDoc));          // commit + bump revision
    pub fn undo(&mut self) -> bool;  pub fn redo(&mut self) -> bool;
    pub fn switch_version(&mut self, i: usize);
    pub fn resolve(&mut self, r: Resolution);
    /// Throw away everything not yet saved: versions, their names, the current version, export details and
    /// histories are rebuilt from `last_saved` alone (R3-B2); `revision = saved_revision`.
    pub fn discard_unsaved(&mut self);
    /// The queue has handed back a snapshot this photo was opened from: its edits are no longer owned by
    /// anything else, so the photo becomes dirty.
    pub fn take_back(&mut self);                                   // bumps revision
}
pub enum Resolution {
    CheckEqual { stamp: SourceStamp }, CheckDiffers { full_hash: String }, CheckFailed, SourceChanged,  // from the session
    KeepEdits, StartAgain, UseOrphan, IgnoreOrphan }                                                     // from the user
/// How the stored edits were found. What may be done with them is `scan_match` and `read_only`, not this.
pub enum OpenOutcome { Fresh, Loaded, FromQueue, Carried, RecoveredFromBackup,
    OrphanFound { path: PathBuf, sidecar: Sidecar },   // read by `open`, so *Use them* needs no further read
    NewerApp, Unreadable(String), DamagedNoBackup }
/// Pure: may the open photo's state be dropped right now?
#[derive(Clone, Copy, Debug, PartialEq)] pub enum Leave { Yes, SubmitThenYes, WaitForCheck, NeedsDecision }
pub fn may_leave(dirty: bool, scan_match: ScanMatch, read_only: bool) -> Leave;

// rebuild of the reduced levels (B4, R2-B3)
pub type RebuildKey = (InputProfileChoice, ScanType);
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct RebuildId(pub u64);
pub struct RebuildState { pub displayed: RebuildKey, pub requested: Option<(RebuildId, RebuildKey)>,
    pub failed_for: Option<RebuildKey> }
#[derive(Debug, PartialEq)] pub enum RebuildAction { Nothing, Start(RebuildKey), CancelRequested }
impl RebuildState {
    /// Called after every change of the current document and after every rebuild result.
    pub fn action(&mut self, wanted: &RebuildKey) -> RebuildAction;
}

// autosave.rs
pub struct Debounce { /* */ }
impl Debounce { pub fn new(delay: Duration) -> Self; pub fn touch(&mut self, now: Instant);
    pub fn due(&mut self, now: Instant) -> bool; }

// save_queue.rs (B1, R2-B1, R2-B2, R2-M1): the only thing in the app that writes or renames sidecars
/// Pixels for the 256 px preview: the smallest reduced level (at most 512 px a side) and the input profile.
/// Holding it keeps about 1.5 MB alive, never a scan.
pub struct PreviewSource { pub level: Arc<Raster>, pub input: IccProfile }
pub enum Baseline { Known, Compute { expected: SourceStamp } }   // Known: `sidecar` already carries the hash
/// One logical save of one scan's edits. Self-contained: needs nothing from the open photo once submitted.
pub struct SaveRequest { pub scan: PathBuf,          // the queue's key: the scan the edits belong to
    pub photo: PhotoId, pub revision: u64,           // echoed in the ack; the queue never compares them
    pub sidecar: Sidecar, pub baseline: Baseline,
    pub preview: Option<PreviewSource>, pub fallback_dir: PathBuf }
/// `written` is the exact sidecar that is now on disk, including the fields the writer filled in (the baseline
/// hash). It is the only thing `last_saved` is ever set from after opening (R3-B2).
pub struct Saved { pub path: PathBuf, pub in_fallback: bool, pub full_hash: String, pub written: Arc<Sidecar> }
pub enum SaveFailure { SourceChanged, Other(String) }
pub struct SaveAck { pub seq: u64, pub scan: PathBuf, pub photo: PhotoId, pub revision: u64,
    pub result: Result<Saved, SaveFailure> }
/// Does one whole save. The real one is `DiskWriter` (disk_writer.rs).
pub trait SidecarWriter: Send + 'static { fn write(&mut self, req: &SaveRequest) -> Result<Saved, SaveFailure>; }
pub struct QueueStatus { pub busy: bool /* anything waiting, being written or awaiting a retry */,
    pub failed: Vec<(PathBuf, String)> /* held after failing */ }
pub struct SaveQueue { /* one writer thread; per scan: at most one waiting, one being written, one held after failure */ }
impl SaveQueue {
    pub fn new(writer: impl SidecarWriter, wake: impl Fn() + Send + Sync + 'static) -> Self;
    /// Takes ownership **now, on the calling thread**, before returning. Returns the request's sequence number.
    pub fn submit(&self, req: SaveRequest) -> u64;
    pub fn poll(&self) -> Vec<SaveAck>;
    /// The newest snapshot for this scan not yet confirmed written (waiting, else being written, else held).
    pub fn latest_unsaved(&self, scan: &Path) -> Option<Unsaved>;      // carried: false
    pub fn status(&self) -> QueueStatus;
    pub fn is_idle(&self) -> bool;                                      // !busy && failed.is_empty()
    pub fn retry_failed(&self);                                         // not those that failed with SourceChanged
    /// Forget a held snapshot, because the open photo has the same edits and has been told (`take_back`).
    pub fn take_failed(&self, scan: &Path) -> bool;
    pub fn discard_failed(&self);          // only after the user has chosen "Close without saving"
}

// session.rs: every rule about what happens when. No window, no egui.
pub enum Action { Open(PathBuf), CancelLoad, Edit(Box<dyn FnOnce(&mut EditDoc)>), Undo, Redo,
    AddVersion(String), RenameVersion(usize, String), DeleteVersion(usize), SwitchVersion(usize),
    Resolve(Resolution), DiscardUnsaved, Reload, RetryFailedSaves, RetryRebuild,
    RequestClose, CloseAnyway /* after the dialog */ }   // Task 16 adds Export, CancelExports
pub enum Effect { Repaint, CloseWindow }
pub struct Session { /* Worker, SaveQueue, Arc<TileCache>, Arc<ScanMemory>, the open photo (LoadedPhoto + RebuildState
                        + Debounce), the load in progress, edits carried over a reload, banners, a pending close */ }
impl Session {
    pub fn new(worker: Worker, queue: SaveQueue, cache: Arc<TileCache>, mem: Arc<ScanMemory>, dirs: AppDirs) -> Self;
    pub fn act(&mut self, action: Action, now: Instant) -> Vec<Effect>;     // something the user did
    /// Call every frame: drains `Worker::poll` and `SaveQueue::poll`, fires the debounce, advances a pending close.
    pub fn pump(&mut self, now: Instant) -> Vec<Effect>;
    pub fn view(&self) -> SessionView;   // everything the window draws from: photo, banners, dialogs, what is enabled
}
/// Pure: what a close request should do next.
#[derive(Debug, PartialEq)] pub enum CloseStep { CloseNow, Wait, AskUnsaved, AskExports }
pub fn close_step(leave: Leave, carried_edits_held: bool, queue: &QueueStatus, exports_active: bool,
    close_anyway: bool) -> CloseStep;

// export/folder_memory.rs
#[derive(Default, Serialize, Deserialize)]
pub struct FolderMemory { pub film: Option<FilmSetup>, pub meta: ExportMeta }
pub fn load_folder_memory(config_dir: &Path, folder: &Path) -> FolderMemory;
pub fn save_folder_memory(config_dir: &Path, folder: &Path, m: &FolderMemory) -> std::io::Result<()>;
```
- `Worker::new` (Task 13a) gains a `store: Arc<dyn EditsStore>` argument, because `PhotoState::open` runs inside `Job::Load` on the worker. `LoadedPhoto` (Task 13a) replaces its `doc` field with `state: PhotoState` and `outcome: OpenOutcome`.

**`Session`: one place for every "what happens when" rule**

Both outside reviews, and the in-house check, found their problems where separately specified parts meet. `Session` is where they meet, so that is where the rules live, and it has no window in it. The eframe app (`app.rs`) is a thin shell: it turns input into `Action`s, calls `pump` each frame and draws `view()`. It contains **no** decisions about saving, leaving, closing, reloading, rebuilding or memory. The milestone tests in `tests/persistence.rs` drive a real `Session` with the real `Worker`, `SaveQueue`, `DiskWriter` and `pe_sidecar`, so they exercise the code the app runs, not a copy of its logic.

**Design choices made to keep this small.** Three mechanisms in earlier drafts were removed because each needed rules of its own at every meeting point: (1) "set the old file aside" is no longer an instruction passed around with a save; the writer decides it from what it finds on disk (Task 12, `lineage`). (2) A fallback file or an adopted orphan is never renamed or deleted as a side effect of some other step. (3) Edits are carried across a *Reload* in exactly one way, and always arrive needing an answer.

**The document in memory**

- `histories[i].current()` is the source of truth for version `i`'s document. `last_saved` is only a record of what is on disk.
- `PhotoState::open` is the **only** place stored edits are read into an open photo. It runs inside `Job::Load`, between `fingerprint` and `resolve_input_profile`.
- **No sidecar file is created until the first edit** (`revision == 0` → nothing submitted), so merely looking at a scan leaves its folder untouched.

**Opening: where the stored edits come from**

1. **`unsaved` from the save queue** (`carried: false`). Use it; the disk is not read (`FromQueue`). `last_saved` is that snapshot. The photo starts clean (`revision == saved_revision == 0`): the queue owns those edits and will write them.
2. **Otherwise read the disk.** `store.load` is called for the sidecar beside the scan and for `fallback_path(data_dir, scan_path, fingerprint)`, each giving a `Found`, and `choose_edits` decides. This table is the whole rule:

   | Beside the scan | Fallback folder | Result |
   |---|---|---|
   | `TooNew` (either place) | any | `NewerApp`: read-only. A newer file is never bypassed for an older one. |
   | `Unreadable` (either place) | any, except `TooNew` | `Unreadable`: read-only, with *Try again*. A file that exists but cannot be read is never treated as absent or damaged: it may be newer than anything else. |
   | `Missing` | `Missing` | Nothing stored: go to step 3. |
   | `Valid` | `Missing` or `Damaged` | Use the one beside the scan. |
   | `Missing` or `Damaged` | `Valid` | Use the fallback one. |
   | `Valid` | `Valid`, and the fallback's `supersedes` lists the other's `lineage` | Use the fallback one (it was made by *Start again* when the folder could not be written). |
   | `Valid` | `Valid`, and the one beside the scan `supersedes` the fallback's `lineage` | Use the one beside the scan. |
   | `Valid` | `Valid`, same non-empty `lineage` | Use the one with the higher `save_count`; beside the scan if equal. |
   | `Valid` | `Valid`, otherwise (unrelated) | Use the one beside the scan; a notice says other edits exist in the app's folder. `save_count` is never compared between unrelated files. |
   | `Damaged` | `Missing` or `Damaged`; or `Missing` and `Damaged` | `DamagedNoBackup`: `Unconfirmed(EditsDamaged)`, a fresh document on screen. |

   `Valid { recovered: true }` (the file itself was damaged or missing and its `.bak` was used, Task 12) gives `RecoveredFromBackup`; otherwise `Loaded`. `last_saved` is the chosen sidecar.
3. **Nothing stored, but `store.find_orphan` finds edits under another name** → `OrphanFound`, carrying the orphan's path and content; `Unconfirmed(OrphanOffered)` with a fresh document on screen.
4. **Nothing** → `Fresh`. `last_saved` is the fresh document.
5. **Then, if `unsaved` was carried over a reload** (`carried: true`): the disk has been read as above, so `last_saved`, `read_only` and the outcome describe what is really there. The carried edits are laid over it as unsaved changes: the histories start from the carried documents, `revision = 1`, `saved_revision = 0`, the outcome is `Carried`, and `scan_match = Unconfirmed(CarriedOver)` whatever the rules below would have said. Carried edits are never trusted without the user's answer. **If what is on disk makes the photo read-only** (`NewerApp`, `Unreadable`), the carried edits are not laid over it at all: `open` leaves them out and says so in the outcome, and `Session` keeps them in its `carried` slot (see "Leaving").

**Is this still the same scan? *(M1, R2-B5)***

For everything except the cases already given a state above, `open` sets `scan_match` by the first rule that applies (this list is the authority; Task 6 explains the reasoning):

1. `Fresh` → `Trusted`.
2. The stored fingerprint differs from the file's → `Unconfirmed(FingerprintDiffers)`.
3. The edits came from the save queue (step 1 of "Opening") and their recorded modified time equals the file's → `Trusted`. They were submitted by a photo that was itself `Trusted`, for the same file; their whole-file hash may simply not have been written yet.
4. No stored whole-file hash → `Unconfirmed(NoBaseline)`. A missing baseline is never treated as a match, whatever the modified time says.
5. The stored modified time equals the file's → `Trusted`. This is a heuristic acceptance, not a verification.
6. Otherwise → `Checking`.

- `may_persist()` is true only for `Trusted` and not read-only. While it is false: edits are accepted and kept in memory; **nothing is submitted to the save queue, so every file on disk is left byte-for-byte untouched**; Export is disabled with the reason shown.
- `Checking`: the session submits `Job::VerifyScan { photo, path, expected: source }` → `hash_source` → `Done::ScanVerified { photo, result }`. **Every possible result leaves `Checking`:** equal to the stored hash → `resolve(CheckEqual)`: `Trusted`, and the stored modified time is updated (a change to save). A different hash → `Unconfirmed(HashDiffers)`. `SourceChanged` → `Unconfirmed(SourceChangedSinceOpen)`. Any other error (the drive has gone, the read failed) → `Unconfirmed(CouldNotCheck)`. The job is cancelled only when the photo is dropped, and a dirty photo is not dropped while `Checking` (see "Leaving").
- `Unconfirmed` shows a banner with the answers that fit the doubt:
  - `FingerprintDiffers`, `HashDiffers`: "This scan may not be the one these edits were made for." `NoBaseline`: "These edits have no record of which scan they belong to." `CouldNotCheck`: "Couldn't check that these edits belong to this scan (<reason>)." Each with *Keep edits* / *Start again*.
  - `EditsDamaged`: "The edits file is damaged and there is no backup." with *Start again*.
  - `OrphanOffered`: "Edits were found for this photo under a different name." with *Use them* / *Ignore*.
  - `SourceChangedSinceOpen`: "This scan file has changed on disk since it was opened." with *Reload*.
  - `CarriedOver`: "The scan file changed while this photo was open. Your unsaved changes were made on the earlier version." with *Keep my changes* (`KeepEdits`) / *Discard them* (`DiscardUnsaved`).
  - Whenever the photo is dirty, every banner also has *Discard my changes* (`DiscardUnsaved`), so there is always a way out that needs nothing from the disk.
- What the answers do. Every one of them only changes state in memory. Nothing on disk changes until the next ordinary save, and what that save does to an older file is decided by the writer from what it finds (Task 12):
  - *Keep edits* / *Keep my changes* → `Trusted`; `revision` is bumped; the next save records a new baseline for the file as it is now (`Baseline::Compute`).
  - *Start again* → a fresh document with a **new `lineage`**, whose `supersedes` list is the old one's plus the old `lineage`, and whose `save_count` carries on from the old one; `Trusted`; `revision` is bumped. When this is saved, Task 12's `save` sees a file of a different lineage (or a damaged one) at the destination and keeps a copy of it as `.replaced` before replacing it. No instruction to do so travels with the request, so none can be dropped when a request is replaced, fails or the photo is reopened; and a second save, finding its own lineage there, does nothing of the kind. If the folder cannot be written, the save goes to the fallback folder, and the `supersedes` list is what makes `choose_edits` prefer it over the old file left beside the scan.
  - *Use them* → the orphan's content (already held in `OpenOutcome::OrphanFound`) becomes this photo's edits, keeping its `lineage`; `revision` is bumped; then rules 2 to 6 are applied to that content. The orphan file is not touched, now or later: once this photo has a sidecar of its own, `find_orphan` is no longer consulted for it. *Ignore* → `Trusted`, fresh.
  - *Discard my changes* / *Discard them* → `discard_unsaved`; for `CarriedOver` the state then follows rules 1 to 6 for what is on disk.
  - *Reload* → see "Leaving".

**Saving *(B1, R2-B1, R2-B2, R2-M1)***

One rule carries the design: **the instant the app decides to save, the save queue owns a complete, self-contained copy of what must be written. Nothing that happens afterwards (a slow preview, a photo switch, the window closing, a reopen) can lose it or get ahead of it.**

- *Ownership is handed over synchronously (R2-B1).* `PhotoState::snapshot` builds the whole `SaveRequest` on the UI thread and `SaveQueue::submit` takes it before returning. There is **no preparation stage**. The preview is not made beforehand: the request carries a `PreviewSource` and the **writer thread** renders and encodes the 256 px JPEG as part of the write. If that fails for any reason the sidecar is written without a preview; a preview can never delay or block a save.
- *Order is the order of submission (R2-B2).* The queue numbers requests itself (`seq`, one counter for the life of the process). It never looks at `revision` or `PhotoId` to decide order. Per scan it holds at most one waiting request: a new `submit` for the same scan replaces a waiting one and clears a held one, which is safe because every snapshot is the complete state and all submissions come from the one UI thread. The single writer thread takes waiting requests in `seq` order, one at a time. The queue keeps **no per-scan history** once a write is acknowledged, so nothing is left to mis-compare when the same scan is opened again.
- *Acknowledgements are scoped to one opening (R2-B2).* A `SaveAck` echoes `photo` and `revision`. `PhotoState::acknowledge` ignores an ack whose `photo` is not its own (`PhotoId` is the unique token of the `Load` that opened it), and one older than `saved_revision`; otherwise it sets `saved_revision`, `saved_to` and `last_saved` together.
- *What was written comes back with the ack (R3-B2).* The working document can change while a write runs, so `last_saved` cannot be rebuilt from it afterwards, and a revision number cannot recreate a renamed version or changed export details. The writer therefore returns the sidecar it actually wrote (`Saved::written`: the submitted snapshot with the baseline fields the writer added), and `acknowledge` stores that. `discard_unsaved` then returns to exactly what is on disk. Nothing else needs to remember a snapshot.
- *Reopening never reads stale disk state (R2-B1).* `Session` passes `SaveQueue::latest_unsaved(scan)` into every `Job::Load` (unless it is carrying edits over a reload, below). If it is `Some`, `open` uses it and does not read the disk. The request stays in the queue and is written in its turn; its ack carries the old `PhotoId` and is ignored by the new `PhotoState`, which is correct, because the new one has nothing of its own to save yet. Whether those edits ended up beside the scan or in the fallback folder is learned from the notice shown when that write is acknowledged, not from the new `PhotoState`.
- *When a save is submitted:* 500 ms after the last change (`Debounce`), and at once when the user switches version or leaves the photo. Only if `may_persist()` and dirty.
- *The baseline hash is part of the first save (R2-B5).* A photo with no stored whole-file hash submits with `Baseline::Compute { expected: source }`. The writer calls `hash_source(scan, expected)` and writes the hash into the sidecar. A second request submitted before the first ack is also `Compute`; the cost is one repeated hash. Every sidecar this app writes therefore has a baseline, and it is never a separate job that leaving the photo could cancel.
- *If the file is no longer the one that was loaded:* `hash_source` reports `SourceChanged` and the save fails with `SaveFailure::SourceChanged`; nothing is written, and it is never retried, because a retry cannot succeed. What `Session` does with the ack depends on what is open. A photo that is **frozen** (it has passed the leave gate and another load is pending) counts as *not open* here, because it is about to be dropped and can no longer be answered for:
  - the scan is open, and the ack is for this opening → `take_failed` (the queue forgets the snapshot; the photo has the edits and is already dirty), then `resolve(SourceChanged)`;
  - the scan is open, but the ack is for an earlier opening → this photo was opened from that very snapshot and believed the queue would write it. `take_failed`, then `PhotoState::take_back` (so the photo is now dirty and owns the edits), then `resolve(SourceChanged)`;
  - the scan is not open → the snapshot stays held and is listed in `status().failed` as "<name>: the scan file changed; open it to decide". Opening it uses that snapshot by the normal rules, and its first save replaces the held one.

  In the first two cases the queue is idle again and the user sees the *Reload* banner. If a frozen photo is unfrozen (its pending load failed or was cancelled), `Session` applies these rules then to anything held for its scan.
- *Opening a scan whose snapshot is being held after a failure.* The reopened photo takes the snapshot over when it is installed: `take_failed`, then `take_back`, so the photo is dirty and the held entry is gone. It then saves under its own stamp if it is `Trusted`, or shows its banner if not. A held snapshot can therefore never sit beside an open, clean photo of the same scan with nothing to click.
- *Beside the scan, or in the fallback folder: one logical save (R2-M1).* The writer tries `sidecar_path(scan)` first. If the scan's folder cannot be written (permission denied or read-only file system when creating the temporary file, after Task 12's retries), the **same request** is written to `fallback_path(fallback_dir, scan, fingerprint)` and acknowledged as `Saved { in_fallback: true, .. }`. One request, one ack, one slot; nothing is re-enqueued and no failed entry is left behind. The app then shows: "This folder can't be written to, so your edits are being kept in the app's own folder instead." The fallback file is named from the scan's **path and** fingerprint, so a copy of the scan in another folder does not find it, and two identical scans in two folders do not share one. After a later save succeeds beside the scan, the writer renames that scan's fallback file to `.replaced` (numbered if taken). **It is never deleted**, so even where two computers have each saved edits for the same scan, nothing is destroyed by choosing one. `snapshot()` sets `save_count` to `last_saved.save_count + revision`, so it rises with every save within one `lineage`.
- *A sidecar the app may not replace.* `pe_sidecar::save` (Task 12, step 0) refuses to replace a file from a newer version, or one it cannot read; such a save fails and is retried or held like any other failure.
- *Other failures* are retried three times, 2 s apart (unless a newer request for the same scan is waiting, in which case the failed one gives way to it). After that the snapshot is held, never discarded, and listed in `status().failed`; the app shows a banner naming the file with the error text and *Try again*.

**Leaving a photo, reloading it, and closing**

- *One gate for dropping a photo's state.* Opening another photo, a load that needs the open photo's memory, and closing the window all go through `may_leave`: not dirty, or read-only → `Yes`. Dirty and `Trusted` → `SubmitThenYes`: `submit` (synchronous), then go on at once; the switch does not wait for the disk. Dirty and `Checking` → `WaitForCheck`: the request is remembered and proceeds when the check resolves, which every outcome does; the status line says "Checking this scan…". Dirty and `Unconfirmed` → `NeedsDecision`: the request is dropped and the banner is brought forward; the user answers it (or chooses *Discard my changes*) and asks again.
- *The outgoing photo is frozen from the moment it passes the gate.* While the next photo loads (2 to 6 seconds) the old one stays on screen but is view-only: edits, undo, version changes and banner answers are refused. So nothing can be changed after the gate and then dropped unsaved. If the load fails or is cancelled, the photo is unfrozen. If the load needs its memory (`NeedsMemory`), it can be dropped at once, safely, because it passed the gate and has not changed since.
- *Reload does not go through the gate, because it drops nothing.* *Reload* (the `SourceChangedSinceOpen` banner) opens the same scan again from the file as it is now. If the photo is dirty, `Session` first **copies** its edits into its own `carried` slot (an `Unsaved` with `carried: true`) and passes them to the load in place of `latest_unsaved`; the photo is frozen as for any load. `Session` keeps the copy until the reopened photo is installed **with those edits in it**, at which point they live in the new `PhotoState` (dirty, `Unconfirmed(CarriedOver)`) and the slot is cleared. If the reopened photo is read-only (its edits file is locked or from a newer version at that moment), the edits stay in the slot and the banner says "Your unsaved changes are being held, but this photo's edits file can't be used right now (<reason>)." with *Try again* (the same reload, carrying them again) and *Discard them*. If the load fails and the old photo is still there, it is unfrozen, still dirty, and the slot is cleared. If the old photo had to be released for memory and the load then fails, no photo is open, **the slot still holds the edits**, and the banner says "Couldn't reopen <name> (<reason>). Your unsaved changes are being held." with *Try again* (the same reload) and *Discard them*. While the slot is occupied, closing asks first, and opening a different photo is refused until the user has chosen *Try again* or *Discard them*: carried changes are never dropped as a side effect of something else.
- *Try again* on an `Unreadable` photo is a plain `Open` of the same scan from disk, unless the `carried` slot holds changes for it (previous point). Changes made to a read-only photo itself are not kept (its banner has said so from the start), so those are never carried.
- *When a load lands,* `Session` drops the old photo, calls `TileCache::set_scan(scan.id)` for the new one, and installs it. If an ordinary load fails after the old photo was released for memory, the old photo is opened again as an ordinary load (it had passed the gate, so everything of its own is in the save queue or on disk); if that fails too, no photo is open and the banner says why.
- *Closing* (`close_step`). The close request is intercepted (`ViewportCommand::CancelClose`) and kept pending; `pump` re-evaluates it every frame, in this order:
  1. `Leave::WaitForCheck` → `Wait`. `Leave::NeedsDecision`, or edits held in the `carried` slot → `AskUnsaved` ("This photo's changes haven't been saved because …", with the banner's answers and *Close without saving*). `SubmitThenYes` → submit, then go on.
  2. Exports running or queued → `AskExports` ("An export is still running." *Wait* / *Cancel it and close*; a cancelled export removes its own temporary file, Task 11).
  3. `queue.busy` → `Wait`, showing "Saving…".
  4. `queue.failed` not empty → `AskUnsaved` ("Some edits could not be saved: <file names>" with *Try again* and *Close without saving*).
  5. Otherwise → `CloseNow`.

  *Close without saving* (`Action::CloseAnyway`) gives up exactly three things: the open photo's unsaved changes, any edits in the `carried` slot, and snapshots held after failing (`discard_failed`). **It does not abandon healthy saves:** anything waiting, being written or awaiting a retry is still written, and the window closes when `queue.busy` is false. Because ownership passes inside `submit`, "busy" covers everything between the decision to save and the bytes on disk: waiting, baseline hashing, preview rendering, writing and retries.

**Rebuilding the reduced levels after a profile change *(B4, R2-B3)***

What a rebuild is, and is not. Changing the input profile or scan type is an ordinary edit: committed, undoable and saved like any other. Level 0 is the scan's own numbers and does not depend on the profile, and every tile is converted with the profile in the current document, so **100% view and export are correct at once**. The only thing that goes stale is the reduced levels used below 100%, which were averaged in the old profile's linear light. A rebuild recomputes them from level 0 in memory (`build_reduced`, Task 6): no file is read and the sidecar is not involved. A rebuild therefore **never changes the document, and its failure never needs anything undone**.

- *An unusable choice is refused before it becomes an edit.* The drop-down offers only profiles of the right kind for the scan (grey or colour). A profile picked from a file is read and parsed on the worker (`Job::ReadProfile`), and the edit is committed only if `resolve_input_profile` accepts it; otherwise an error banner is shown and the document is unchanged.
- *Three keys, kept apart.* `displayed` is the key the on-screen reduced levels were built for. `wanted` is the `RebuildKey` of the current document of the current version. `requested` is the key of the rebuild now running, with its `RebuildId`. `RebuildState::action(wanted)` first clears `failed_for` if it is not `wanted` (a failure is only remembered while the user stays on the key that failed), then:
  - `wanted == displayed` → `CancelRequested` if something is running, else `Nothing`;
  - `wanted != displayed` and `requested` is for `wanted` → `Nothing` (**an unrelated edit, such as a rotation, does not restart identical work**);
  - `wanted != displayed` and `failed_for == Some(wanted)` → `Nothing` (no automatic retry loop; the banner, which stays up for as long as `failed_for` is set, has *Try again*, which clears it);
  - otherwise → `Start(wanted)`, which cancels any other rebuild and records a new `RebuildId`.

  `Session` calls `action` after every change of the current document (edit, undo, redo, version switch) and after every rebuild result.
- *The job.* `Job::Rebuild { photo, id, scan, profile, key }` reserves the new levels' bytes in the memory ledger, then runs `Linearizer::from_profile` → `build_reduced` → `scan.with_reduced(..)` → `Renderer::new`, and replies `Done::Rebuilt { photo, id, key, result }`. It holds level 0 only while it runs; when its photo is dropped or it is superseded it is cancelled and lets go at the next cancellation check.
- *The result.* A result is acted on **only if** `photo` is the open photo and `id` is the `RebuildId` in `requested`. Any other result, success or failure, is dropped with no effect at all. For a current result: `requested` is cleared; on success the new scan and renderer are swapped in and `displayed = key`; on failure `failed_for = Some(key)` and a banner says "Couldn't refresh the zoomed-out view (<reason>). The picture below 100% may be very slightly off; 100% and exports are exact." In neither case are the document, the histories, `revision`, `saved_revision` or the selected version touched.
- Two different keys can resolve to the same profile (for example `Auto` and an explicit choice of the profile `Auto` picks). The rebuild then produces identical levels; this is harmless and not optimised.
- While a rebuild runs the old levels stay on screen (with a small progress mark) and the view position is kept. Tiles drawn from them are cached under the old levels' `built_for` (Task 9), so they cannot be served after the swap.

**Panels and controls**

- `read_only` (`NewerApp`, `Unreadable`): `edit` still works for the session but nothing is ever submitted for saving, and a banner says so from the moment the photo opens.
- Film setup panel: three controls (Scan type, Film, Souped) bound to `EditDoc.film`; an Input profile drop-down bound to `EditDoc.input_profile` (`Auto` shows the resolved profile's description). Changing Film or Souped also updates `FolderMemory.film` for the scan's folder.
- Rotate: toolbar buttons and Ctrl/Cmd+`]` / Ctrl/Cmd+`[` (clockwise / anticlockwise). Undo/redo: Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z. After rotation the view re-fits.
- Versions (top bar): drop-down of names; *New version* (copies current; asks for a name, default `Version N`); *Rename*; *Delete* (disabled when only one). Each version has its own `History`; undo never crosses versions.
- `OpenOutcome` notices: `RecoveredFromBackup` → "The edits file was damaged. The last good copy was restored."; `NewerApp` → the `TooNew` text; `Unreadable` → "Couldn't read this photo's edits file (<reason>). Nothing will be saved." with *Try again*.

- [ ] **Step 1:** Write tests. `SaveQueue` unit tests use a fake `SidecarWriter` that records what it is given and can be told to block at a named point, to fail, or to take a set time. Tests marked **[S]** are in `tests/persistence.rs` and drive a real `Session` with real files; their hooks block or fail the real `DiskWriter` at a named step, hold back a worker job, or delay `pump`.

  *State*
  - `debounce_fires_once_after_quiet_period`: touches at 0, 100, 200 ms → `due(600)` false, `due(701)` true, then false again.
  - `fresh_open_writes_nothing` **[S]**: open a scan with no sidecar → `Fresh`, `Trusted`, not dirty; folder listing unchanged after 2 s of `pump`.
  - `edit_marks_dirty_and_undo_restores`: `edit(rotate)` → `dirty()`, `quarter_turns == 1`; `undo` → 0, and `revision` has gone up twice (an undo must also reach disk).
  - `versions_have_separate_histories`: rotate in version 0; add version; rotate again in version 1; switch to 0; `undo` → version 0 at 0 turns, version 1 still at 2.
  - `snapshot_reflects_current_docs`: edit version 1 → `snapshot().sidecar.versions[1].doc` equals `doc()`; `save_count` is `last_saved.save_count + revision`; `scan_modified_ms` is the source stamp's.
  - `acknowledge_does_not_dirty`: after an `Ok` ack that delivers a baseline hash, `dirty()` is false and `revision` is unchanged.
  - `discard_returns_to_last_saved`: save at one turn, rotate twice more, `discard_unsaved` → one turn, not dirty.
  - `discard_after_an_overlapping_save_restores_what_was_written` **[S]** (R3-B2, the reviewer's sequence): rotate, add a version and name it "B&W"; block the writer on that save (S1). While it is blocked rename the version "Mono", change the export details and rotate again (S2, held by the debounce). Release S1 and process its ack → still dirty, `saved_revision` is S1's. `DiscardUnsaved` → the whole state (version names, current version, export details, turns, lineage, `save_count`, baseline hash) equals `pe_sidecar::load` of the file on disk, the version is called "B&W", and the photo is not dirty.
  - `older_ack_changes_nothing`: acknowledge revision 6 (written to the scan folder), then an ack for revision 4 that claims the fallback folder and another sidecar → `last_saved`, `saved_to` and `saved_revision` are all still those of revision 6.
  - `choose_edits_table`: one assertion per row of the table in "Opening", including `TooNew` beside a valid fallback, `Unreadable` in the fallback folder beside a valid neighbour, `Damaged` beside a valid fallback, and both `supersedes` directions.
  - `folder_memory_roundtrip_and_isolated_per_folder`.

  *Save queue: ownership, order, identity*
  - `submit_owns_the_snapshot_before_returning` (R2-B1): `submit` with the writer blocked → immediately `is_idle() == false` and `latest_unsaved(scan)` holds the submitted sidecar.
  - `saves_for_one_scan_run_in_submission_order` (B1): submit three snapshots for one scan while the writer is blocked on the first → the writer sees the first then the third, never two at once.
  - `stale_ack_does_not_clear_newer_edits` (B1): revision 5 is being written; the user edits (revision 6); the ack for 5 → `saved_revision == 5`, dirty. The ack for 6 → clean. An ack for revision 4 arriving last changes nothing.
  - `first_edit_after_reopening_is_saved` **[S]** (R2-B2): open A, ten edits, saved; open B; open A again (a new `PhotoId`); edit once → that edit reaches disk and the photo becomes clean.
  - `ack_from_a_previous_opening_is_ignored` **[S]** (R2-B2): with the writer blocked on a snapshot from A's first opening, open B, open A again, edit once; release → the old ack leaves the new opening dirty; the new opening's snapshot is written next and is what is on disk.
  - `reopen_uses_the_unsaved_snapshot_not_the_disk` **[S]** (R2-B1): disk holds one quarter turn; edit A to three with the writer blocked; A → B → A → the reopened document has three turns, the counting `EditsStore` saw no `load` for it, and it is not dirty. After release, disk holds three.
  - `switching_photo_keeps_the_pending_save` **[S]** (B1): edit A, open B with the writer blocked; unblock → A's edits are on disk in full; B is unaffected.
  - `failed_save_is_kept_and_retried`: writer fails with `Other` → after the retries the snapshot is in `status().failed`; `retry_failed` with the writer healthy → ack `Ok`, idle. A newer `submit` for the same scan clears the held one.
  - `source_changed_failures_are_not_retried`: a held `SourceChanged` failure is untouched by `retry_failed`; `take_failed` leaves the queue idle.

  *Leaving and closing*
  - `may_leave_table`: not dirty → `Yes` for every `ScanMatch`; dirty + `Trusted` → `SubmitThenYes`; dirty + `Checking` → `WaitForCheck`; dirty + `Unconfirmed(_)` → `NeedsDecision`; read-only → `Yes`.
  - `close_step_table`: one assertion per numbered rule in "Closing", including carried edits held → `AskUnsaved`, and `close_anyway` with a healthy request still waiting → `Wait`, then `CloseNow`.
  - `close_anyway_still_writes_healthy_saves` **[S]**: A's save is waiting behind a blocked write; B is open, dirty and `Unconfirmed`; `RequestClose` → `AskUnsaved`; `CloseAnyway`; release → A's edits are on disk before `CloseWindow`; B's file is untouched.
  - `close_waits_for_everything_the_save_needs` **[S]** (R2-B1): edit, `RequestClose` with the `DiskWriter` blocked **inside its preview step** → no `CloseWindow` however long `pump` runs; release → `CloseWindow`, and the edit is on disk. Repeated with the block inside the baseline hash.
  - `preview_failure_does_not_stop_the_save` **[S]** (R2-B1): a `PreviewSource` whose profile cannot be used → the sidecar is saved and loads, `load_preview` is `None`. With no preview source at all → the same.
  - `edit_during_a_pending_switch_is_not_lost` **[S]**: rotate A; `Open(B)` with B's load held back; try to rotate A again → refused (frozen), and the view says so; let B land → A's sidecar holds exactly one turn. Cancel instead of landing → A is editable again.
  - `photo_released_for_memory_was_already_saved` **[S]**: budget for one scan; edit A; `Open(B)` → A's snapshot is in the queue before `NeedsMemory` is acted on; after B loads, A's edit is on disk.
  - `close_with_an_export_running` **[S]** (after Task 16): `RequestClose` → `AskExports`; *Cancel it and close* → no `.part` file remains, then `CloseWindow`.

  *Reload* **[S]**
  - `reload_carries_changes_and_asks`: open A (with a saved sidecar of one turn), rotate twice more with saving held back by `Checking`; the check reports `SourceChanged`; `Reload` → the reopened photo shows three turns, is dirty, `Unconfirmed(CarriedOver)`; nothing has been written. *Discard them* → one turn (what is on disk), and the state follows the ordered list. In a second run, *Keep my changes* → saved, with a baseline for the file as it now is.
  - `reload_is_not_blocked_by_the_gate`: in `Unconfirmed(SourceChangedSinceOpen)` and dirty, `Open(other)` is refused with `NeedsDecision`, but `Reload` proceeds.
  - `carried_changes_are_never_trusted_unasked`: carried edits whose fingerprint and modified time match the reopened file → still `Unconfirmed(CarriedOver)`.
  - `carried_changes_survive_a_failed_reload`: budget for one scan, so the reload releases the old photo; make the reload fail (file removed) → no photo open; the banner offers *Try again* / *Discard them*; `RequestClose` → `AskUnsaved`; restore the file, *Try again* → the changes are there, `Unconfirmed(CarriedOver)`.
  - `carried_changes_meet_a_locked_edits_file`: as `reload_carries_changes_and_asks`, but the sidecar is locked when the reload lands → the photo is read-only, the changes are **not** shown as part of it, the banner offers *Try again* / *Discard them*, `Open(other)` is refused and `RequestClose` gives `AskUnsaved`; release the lock, *Try again* → the changes are there, `Unconfirmed(CarriedOver)`.
  - `reload_of_a_read_only_photo_reads_the_disk`: `Unreadable` photo, rotate, release the lock, *Try again* → the real edits from disk are shown (not the rotation), and the sidecar's bytes are unchanged throughout.

  *Fallback folder* **[S]** (the scan folder is made unwritable with a `DiskWriter` hook that makes creating a file there fail with permission denied; a manual check in Step 5 uses a really read-only folder, because a folder's read-only attribute on Windows does not stop files being created in it)
  - `fallback_is_one_logical_save` (R2-M1): edit → exactly one ack, `in_fallback: true`; nothing in `status().failed`; idle; the photo is clean. `RequestClose` → `CloseWindow`. A new `Session` opens the scan → the fallback edits load.
  - `return_to_the_scan_folder_retires_the_fallback`: then make the folder writable and edit → `in_fallback: false`; the fallback file has been renamed to `.replaced`, not deleted.
  - `fallback_belongs_to_one_path`: copy the scan to another folder → opening the copy is `Fresh` and saving it leaves the first scan's fallback file in place. Two identical scans in two unwritable folders keep separate fallback files.
  - `start_again_in_an_unwritable_folder`: a valid sidecar beside the scan in an unwritable folder, opened as `Unconfirmed(FingerprintDiffers)`; *Start again*; edit → saved to the fallback folder (the queue is idle, the photo clean); the file beside the scan is untouched; a new `Session` opens the scan → the new edits, because the fallback `supersedes` the old lineage.

  *Stored edits that must not be overwritten* **[S]**
  - `locked_sidecar_is_not_treated_as_missing`: the sidecar is held open with no sharing (Windows) or made unreadable (macOS) while the photo opens → `Unreadable`, read-only; edits are not saved; the file's bytes are unchanged.
  - `newer_main_with_older_backup_is_never_overwritten`: main has `format_version: 999`, `.bak` is a valid v1 → `NewerApp`, read-only; main's bytes are unchanged after edits and a close. Calling the `DiskWriter` directly for that path → `Err`, bytes unchanged.
  - `damaged_with_no_backup_needs_a_decision`: garbage main, no `.bak` → `Unconfirmed(EditsDamaged)`; nothing is written while unanswered; *Start again* and an edit → the garbage file's bytes are found in `.replaced` and the new sidecar loads.
  - `lost_main_with_a_backup_is_recovered`: delete the main file, leaving a valid `.bak` → `RecoveredFromBackup` with the backup's edits, not `Fresh`.

  *Is this still the same scan?*
  - `open_decision_order` (R2-B5): one case per rule of the ordered list, plus the overlaps: no stored hash **and** a different modified time → `Unconfirmed(NoBaseline)`, not `Checking`; a queue snapshot with a matching modified time and no hash → `Trusted`; a queue snapshot whose modified time does not match → rule 4 or later, never rule 3.
  - `nothing_is_written_while_checking` **[S]** (R2-B5): open in `Checking` with the verify job held back; edit, let the debounce fire, edit again, ten times → the sidecar's and the backup's bytes are unchanged. Deliver a differing hash → `Unconfirmed(HashDiffers)`, still unchanged. *Keep edits* → one save, carrying the new hash.
  - `every_check_result_leaves_checking` **[S]**: equal hash; different hash; `SourceChanged`; the scan file deleted mid-check → respectively `Trusted`, `Unconfirmed(HashDiffers)`, `Unconfirmed(SourceChangedSinceOpen)`, `Unconfirmed(CouldNotCheck)`. In each of the last three, with unsaved edits: `Open(other)` is held back by `NeedsDecision`, and *Discard my changes* followed by `Open(other)` succeeds.
  - `start_again_survives_everything` **[S]**: open with `Unconfirmed(HashDiffers)`; *Start again*; edit with the writer blocked behind another scan; edit again; open B; open A again; edit; release → the original sidecar's bytes are in `.replaced`, **exactly one** `.replaced` file exists, and the sidecar holds the latest edits with the new `lineage`.
  - `missing_baseline_is_never_a_match` **[S]** (R2-B5): a sidecar with a matching fingerprint and no `scan_full_hash` → `Unconfirmed(NoBaseline)`; nothing is written until the user decides.
  - `baseline_is_written_with_the_first_save` **[S]** (R2-B5): fresh scan, edit, then `Open(B)` at once → A's sidecar on disk has `scan_full_hash` equal to `hash_source` of the file.
  - `changed_unsampled_region_is_caught_on_reopen` **[S]** (R2-B5): after the above, change one byte in a gap between sampled blocks and set a new modified time; open A → `Checking`, then `Unconfirmed(HashDiffers)`.
  - `quick_return_to_a_fresh_photo_is_trusted` **[S]**: fresh A, edit, `Open(B)` with the writer blocked, `Open(A)` → `Trusted`, the edit is there, no banner.
  - `source_changed_before_first_save` **[S]** (R2-B5): open a scan, append to its file, edit → no sidecar is written; the queue is idle; `Unconfirmed(SourceChangedSinceOpen)`, dirty.
  - `source_changed_for_a_snapshot_from_an_earlier_opening` **[S]**: fresh A, edit, `Open(B)` with the writer blocked; rewrite A's file; `Open(A)` (from the queue's snapshot, clean); release the writer → the save fails `SourceChanged`; the queue is idle; **the open photo is now dirty** and `Unconfirmed(SourceChangedSinceOpen)`; `Open(other)` is refused with `NeedsDecision`. With A not open when the failure arrives → the snapshot is in `status().failed`, and opening A shows its edits.
  - `source_changed_while_frozen_stays_held` **[S]**: open A; append to its file; edit; `Open(B)` at once with B's load held back; let the writer fail `SourceChanged` → the snapshot is still in `status().failed` (not taken back); let B land → A's edits are still held and listed; open A → they are shown, the photo is dirty, and nothing is left in `status().failed`. With B's load cancelled instead → A is unfrozen, the snapshot is taken back, and the *Reload* banner shows.
  - `held_snapshot_is_taken_over_on_reopen` **[S]**: a snapshot for A held after a failure, A not open; make reopening it land `Trusted` (same fingerprint and modified time) → the photo is dirty, `status().failed` is empty, and its next save succeeds; `RequestClose` afterwards → `CloseWindow` with no dialog.
  - `orphan_is_adopted_without_touching_it` **[S]**: rename a scan without its sidecar; open it → `Unconfirmed(OrphanOffered)`; an edit is not saved; *Use them* → the old edits appear and are saved under the new name; the orphan file's bytes and name are unchanged; opening the scan again → `Loaded`, no orphan banner. *Ignore* instead → fresh.
  - `export_is_blocked_unless_trusted`: `may_persist()` false → the export action is refused with the reason text.

  *Rebuild*
  - `rebuild_action_table` (R2-B3): one assertion per rule of `RebuildState::action`, including: fail for P2, change `wanted` to P1 and back to P2 → `Start(P2)` (the failure was forgotten when the user left that key).
  - `profile_change_before_first_autosave_is_kept` **[S]** (B4): fresh open; rotate; choose Adobe RGB; no save has run when the rebuild lands → the document has Adobe RGB and one turn; `undo` twice returns to the opening document; the counting `EditsStore` saw no further `load`.
  - `rotation_during_a_rebuild_does_not_restart_it` **[S]** (R2-B3): start a rebuild; rotate three times → the worker received exactly one `Job::Rebuild`.
  - `failed_rebuild_changes_nothing_else` **[S]** (R2-B3): choose Adobe RGB; rotate while its rebuild is held; fail it (ledger hook) → the document still has Adobe RGB **and** the rotation; history length and `revision` are unchanged by the failure; the banner is shown; no new rebuild starts until *Try again*.
  - `obsolete_rebuild_results_are_ignored` **[S]** (R2-B3): request Adobe RGB, then sRGB before it returns; deliver a failure for the first → no banner, the second is still current; then success for the second → swapped in. The same with the first arriving as a success → not swapped in.
  - `rebuild_result_after_a_version_switch` **[S]** (R2-B3): version 0 uses sRGB, version 1 Adobe RGB. On version 1 choose ProPhoto; switch to version 0 before the rebuild returns; deliver the ProPhoto result as a success, and in a second run as a failure → in both, version 0 is selected and unchanged, version 1's document still has ProPhoto, and the levels on screen are those for sRGB.
  - `changes_that_need_a_rebuild`: switching to a version with a different input profile, undoing a profile change, and redoing it, each produce exactly one `Start`; rotating produces none.
  - `unusable_profile_is_refused_before_the_edit` **[S]**: an RGB profile file chosen for a grey scan → an error banner, `revision` unchanged, history unchanged.

- [ ] **Step 2:** Run `cargo test -p pe-app` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS.
- [ ] **Step 5:** Manual check: open a sample, confirm no `.pedit` appears; rotate → `.pedit` appears within a second or two (the first save also hashes the scan); close and reopen → still rotated; make a version "B&W", rotate it differently, switch between the two; delete the `.pedit` and put garbage in its place with a valid `.bak` → recovery banner; then rotate once more, close, reopen → the new rotation is there and `.bak` still opens in a zip viewer (B2). On a scan with no `.pedit`: rotate, then change the input profile within half a second → the photo is still rotated and the profile choice is kept (B4). Rotate and close the window in the same second → on reopening, the rotation is there (B1). Rotate, press the right arrow at once, come back → the rotation is there (B1). Copy an edited scan and its `.pedit` to another folder with a tool that resets the modified time → "Checking this scan…" appears briefly and the edits are then used (R2-B5). Open a scan from a really read-only place (a folder with write permission denied, or a write-protected card), rotate → the fallback notice appears; close and reopen → still rotated (R2-M1).
- [ ] **Step 6:** Commit: `feat(app): session, film setup, rotation, undo, versions, autosaved sidecar`.

---

### Task 15: Thumbnail strip (`pe-app`)

**Files:**
- Create: `crates/pe-app/src/strip/{listing.rs,thumbs.rs,ui.rs}`
- Modify: `crates/pe-app/src/{app.rs,worker.rs}`
- Test: inline in `listing.rs`, `thumbs.rs`

**Interfaces:**
- Consumes: `peek_meta`, `classify`, `resolve_input_profile`, `pe_engine::quick_preview`, `sidecar::{sidecar_path, load_preview}`, `write_jpeg`, `zune-jpeg` (a normal dependency of `pe-app`), `AppDirs`.
- Produces:
```rust
// listing.rs
pub fn list_scans(folder: &Path) -> Vec<PathBuf>;            // *.tif / *.tiff, case-insensitive, natural order
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering;  // digit runs compare as numbers, case-insensitive
pub fn neighbour(list: &[PathBuf], current: &Path, step: i32) -> Option<PathBuf>;
// thumbs.rs
pub const THUMB_LONG_EDGE: u32 = 256;
pub enum Thumb { Ready { width: u32, height: u32, rgba: Vec<u8> }, Unreadable, Busy /* try again later; never cached (R3-M1) */ }
pub fn thumb_cache_key(path: &Path, len: u64, modified: SystemTime, sidecar_modified: Option<SystemTime>) -> String;
pub fn make_thumb(path: &Path, cache_dir: &Path) -> Thumb;
```
- `make_thumb` source, in order: (1) the sidecar's `preview.jpg` if a sidecar exists (the edited look); (2) `pe_engine::quick_preview(path, input_profile, 256)`, which uses the scan's `Thumbnail` page if present and otherwise reads the `Image` page with row and column subsampling, never the whole image at once. The strip does not call the TIFF reader itself. Add `Job::Thumb { path }` / `Done::Thumb { path, thumb }`. Results are cached as JPEG in the app cache dir under `thumb_cache_key`. Any error → `Thumb::Unreadable` (drawn as a grey tile with the file name), with one exception *(R3-M1)*: `IoError::Busy` from the strip gate (Task 4) is not an error. `make_thumb` returns `Thumb::Busy`, nothing is cached, and the path stays on the wanted list to be tried again after a load or another thumbnail has finished (not sooner than 250 ms later), so two thumbnail jobs and a load never hold three large strips.
- Jobs run at low priority on the worker, visible thumbnails first; the strip scrolls horizontally, highlights the open photo, and shows names beneath. Thumbnails follow the same rule as tiles *(B6)*: the strip keeps a wanted list (those in view plus one screenful either side) that is replaced as it scrolls, at most two thumbnail jobs run at once, and a path no longer wanted is dropped before it runs.
- JPEG bytes from a sidecar's `preview.jpg` or from the thumbnail cache are untrusted *(B5)*: read the JPEG header first and treat anything over 2048 px on a side, or over 4 MiB, as `Thumb::Unreadable` without decoding it.
- Left/Right arrow keys and strip clicks open the neighbour; the current photo's snapshot is handed to the `SaveQueue` first (Task 14; the switch does not wait for the disk, and the snapshot cannot be lost by it); an in-flight load is cancelled.
- The folder is re-listed when the app regains focus.

- [ ] **Step 1:** Write tests:
  - `strip_lists_only_tiffs_in_natural_order` (Review Focus 5): folder with `a_10.tif`, `a_2.TIF`, `a_1.tiff`, `x.jpg`, `a_1.tiff.pedit`, `notes.txt`, a subfolder → `[a_1.tiff, a_2.TIF, a_10.tif]`.
  - `natural_cmp_cases`: `"RR_5" < "RR_14" < "RR_29"`; `"b" > "A"`.
  - `neighbour_stops_at_ends`: step −1 from the first → `None`.
  - `thumb_from_thumbnail_page`: `hdri_raw(1200, 800)` (thumbnail page 400×266) → `Ready`, 256×170 ±1; a thumbnail page smaller than 256 px is used at its own size, never enlarged.
  - `thumb_from_subsampled_image`: single-page 4000×3000 fixture → `Ready`, 256×192. (And in `pe-engine`: `quick_preview_reads_little` — with a counting reader, bytes read from the 36 MB fixture stay under 8 MB.)
  - `thumb_prefers_sidecar_preview`: a sidecar with a solid red `preview.jpg` → thumb is red.
  - `unreadable_file_gets_placeholder` (Review Focus 5): zero-byte `.tif`, and a CMYK header → `Thumb::Unreadable`, no panic.
  - `cache_key_changes_with_sidecar_mtime`.
  - `oversized_preview_is_not_decoded` (B5): a sidecar whose `preview.jpg` header declares 30,000×30,000 → falls through to the scan's own preview (or `Unreadable`), and the decoder's pixel function is never called (probe).
  - `thumb_wanted_list_is_replaced`: want paths 1–20, then 30–40 before any has run (pool paused) → only 30–40 are made.
  - `busy_thumbnail_is_retried_not_failed` (R3-M1; in `tests/strip_gate.rs` of `pe-app`): two large single-strip LZW scans with no thumbnail page and no sidecar; hold the permit → both jobs end `Thumb::Busy`, neither is `Unreadable`, nothing is in the thumbnail cache. Release → both become `Ready`, and a probe on the gate shows it was never held twice. Drop a path from the wanted list while it is busy → it is not retried and `!large_strip_in_use()` at the end.
- [ ] **Step 2:** Run `cargo test -p pe-app strip` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS.
- [ ] **Step 5:** Manual check with `samples/souped-colour/` (seven files, long Unicode-free names with `Copy (2)`): thumbnails fill in without the window freezing; arrow keys step through; an edited photo's thumbnail shows its rotation.
- [ ] **Step 6:** Commit: `feat(app): folder thumbnail strip with next/previous`.

---

### Task 16: Export dialog, presets, metadata (`pe-app`)

**Files:**
- Create: `crates/pe-app/src/export/{presets.rs,dialog.rs}`
- Modify: `crates/pe-app/src/{app.rs,worker.rs,shortcuts.rs}`, `crates/pe-app/src/export/folder_memory.rs`
- Test: inline in `presets.rs`, `dialog.rs` (state logic)

**Interfaces:**
- Consumes: `ExportSpec`, `export`, `output_pixels`, `parse_filename`, `ExportMeta`, `FolderMemory`.
- Produces:
```rust
// presets.rs
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportPreset { pub name: String, pub spec: ExportSpec, pub suffix: String, pub builtin: bool }
pub fn builtin_presets() -> Vec<ExportPreset>;
pub fn load_presets(dir: &Path) -> Vec<ExportPreset>;          // builtins first, then user files by name; a file that fails `validate_spec` is left out
pub fn save_preset(dir: &Path, p: &ExportPreset) -> std::io::Result<()>;
pub fn default_filename(scan: &Path, version_name: &str, version_count: usize, p: &ExportPreset) -> String;
// dialog.rs
pub fn initial_meta(sidecar_meta: &ExportMeta, folder: &ExportMeta, guess: &FilenameGuess) -> (ExportMeta, bool /*from filename*/);
```
- Built-in presets (exact values):
  | Name | Format | Size | Profile | Suffix |
  |---|---|---|---|---|
  | `TIFF 16-bit (print / archive)` | TIFF 16-bit, LZW | Original | Source | `` |
  | `JPEG (web / phone)` | JPEG quality 90 | LongEdgePx(2048) | sRGB | `` |
  | `For cyanoneg` | TIFF 16-bit, no LZW | Print { long_edge_mm: 200, ppi: 360 } | sRGB | `_cyanoneg` |
- User presets are JSON files in `Documents/PhotoEditor/Export Presets/`; built-ins cannot be overwritten or deleted.
- Presets hold an `ExportSpec` only; the Details (metadata) are never stored in a preset. Add `Job::Export { photo, renderer, scan, doc, spec, meta, dest }`, where `photo` is the `PhotoId` of the opening it was requested from, `scan` is `scan.level0_only()` and `renderer` is built on it, `Done::ExportProgress(f32)`, `Done::Exported(Result<PathBuf, String>)`.
- `default_filename`: `<scan stem><" - " + version name, only if more than one version><suffix>.<tif|jpg>`. Characters not allowed in file names (`\ / : * ? " < > |` and control characters) in the version name are replaced with `_`. The dialog's folder defaults to the last export folder used for this scan's folder, else an `Exports` subfolder beside the scan (created on export).
- Dialog (Ctrl/Cmd+E, top-bar button): preset list; format, size (with live resulting pixel dimensions from `output_pixels`), profile, quality; a *Details* section with the four optional metadata fields and a tick-box "Include these details in the file" (default off until any field has been filled for this folder). When all four are empty and `parse_filename` returns something, the fields are pre-filled and labelled "Suggested from the file name. Check before exporting."; the values are only stored once the user exports or edits them. Stored to the sidecar's `export_meta` and to `FolderMemory.meta`.
- Export runs on the worker with a progress bar and Cancel; success shows "Exported to <path>" with a *Show in folder* button; errors show the `EngineError` text. The dialog blocks choosing the scan itself as the destination (and `export` refuses regardless).
- **One export at a time *(B3, B6)*.** A second export requested **from the same opening of the same photo** (the same `PhotoId`) while one is running waits its turn (the button shows "Queued"; at most 8 wait). Any other export cannot be queued behind a running one: the dialog says "Wait for the current export to finish." That includes the same file opened again, which is a new `PhotoId` with its own level 0. Exports are part of `Session` (Task 14): closing the window while any are running or queued asks first, and cancelling them removes their temporary files. 
- **What an export holds *(R2-B4)*.** A running or queued export holds `scan.level0_only()`: a shared reference to level 0 and the metadata. It holds no reduced levels and no IR page, and it never copies level 0. Level 0 does not change when the input profile changes (a rebuild shares it, Task 6), so however many exports are queued from one opening, across however many rebuilds, they all hold **the same one buffer**. Exports from any other opening cannot queue behind them. The most whole-image memory exports can keep alive is therefore one level 0, the exporting photo's, and that buffer is in the memory ledger like every other, so a load that needs the space sees it as in use (Task 13a). An export is refused unless `PhotoState::may_persist()` (Task 14), and its size is validated when it is queued (Task 11 `resolve_export`).
- **Replacing an existing file.** If the chosen destination exists, the dialog asks "Replace <name>?" before the export is queued (the OS save dialog's own prompt where it is used). The old file stays intact until the new one is complete (Task 11).

- [ ] **Step 1:** Write tests:
  - `builtin_values`: the three presets match the table exactly.
  - `user_presets_roundtrip_and_sort`; `builtin_names_cannot_be_saved_over` (`save_preset` with a built-in name → `Err`).
  - `default_filename_cases`: one version, TIFF preset → `Roll 14_19.tif`; one version, cyanoneg preset → `Roll 14_19_cyanoneg.tif`; two versions, current `B&W`, JPEG preset → `Roll 14_19 - B&W.jpg`; version name `a/b:c` → `Roll 14_19 - a_b_c.tif`.
  - `initial_meta_precedence`: sidecar values win over folder values, which win over the filename guess; the flag is true only when the guess was used.
  - `queued_exports_across_rebuilds_hold_one_level0` (Review Focus 15): with the first export blocked, repeat four times: rebuild the photo for another profile, queue another export. Then: every queued job's level 0 is the same allocation (`Arc::ptr_eq`); no queued job holds reduced levels or an IR raster; `mem.used()` equals level 0 + IR + the **current** reduced levels only (the superseded levels have been freed). Leave the photo while they are still queued → `mem.used()` falls to level 0 alone.
  - `malformed_presets_are_dropped` (Review Focus 18): preset files with `LongEdgePx(0)`, a `Print` whose `ppi` is the JSON for a negative number, a quality of 0, and one that is not JSON at all → none appear in `load_presets`; the built-ins and one valid user preset do. `save_preset` with an invalid spec → `Err`.
  - `export_queue_rules` (state logic): a second export from the same `PhotoId` while one runs → queued; a ninth → refused; an export of another photo while one runs → refused with the "Wait…" text; **the same file reopened (a new `PhotoId`) while its earlier export runs → refused**; nothing queued ever runs alongside another export.
  - `reopening_does_not_multiply_level0` (R2-B4): export A (blocked); open B; open A again; try to export → refused; `mem.used()` is at most one export-held level 0 plus the open photo.
- [ ] **Step 2:** Run `cargo test -p pe-app export` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS.
- [ ] **Step 5:** Manual check: export `120-colour/BAD.tif` with each built-in preset; reopen the TIFFs in the app; confirm the JPEG opens in the OS viewer with sane colour; fill in Details and confirm they show in the file's properties.
- [ ] **Step 6:** Commit: `feat(app): export dialog, presets incl. cyanoneg, embedded details`.

---

### Task 17: Sample checks, benchmarks and stage acceptance

**Files:**
- Create: `crates/pe-engine/tests/golden.rs`, `crates/pe-engine/tests/golden/*.tif`
- Modify: `crates/pe-engine/tests/samples.rs`, `crates/pe-engine/examples/open_bench.rs` (both from Task 6b), `docs/superpowers/plans/2026-11-11-stage-1-results.md`
- Modify: `README.md` (status line; how to run)

**Interfaces:**
- Consumes: everything above.
- Produces: `cargo test -p pe-engine --test samples` (skips with a printed note when `samples/` or `PE_SAMPLES` is absent); `cargo run --release -p pe-engine --example open_bench -- <file> [--export <out.tif>]` printing load seconds, export seconds and peak resident memory.

- [ ] **Step 0:** Golden renders (design 12.1.2). `golden.rs` renders three generated 96×64 fixtures (8-bit sRGB, 16-bit Adobe RGB, 8-bit untagged grey) through `export` with fixed documents (one with a clockwise turn) and compares each with a committed 16-bit TIFF in `tests/golden/`, allowing ±2 of 65535 per sample. The same files must pass on Windows and macOS in CI, which is the cross-platform agreement check. Regenerate goldens only by a deliberate, reviewed commit.
- [ ] **Step 1:** Extend `samples.rs`. For every file under `samples/`: the full open order succeeds, `classify` + `resolve_input_profile` give the expected result, a level-2 display tile renders, and an export (`LongEdgePx(512)`, 16-bit TIFF, to a temp folder) reads back. Expected table:
  | Sample | Channels / depth | Pages | Scan type | Notice |
  |---|---|---|---|---|
  | `35mm-colour/64_Bit_HDRi_RAW.tif` | RGB U16 4569×3018 | image, thumbnail, IR | RawNegative | RawNegativeNotConverted |
  | `35mm-colour/Few.tif`, `Lots.tif` | RGB U8 | — | DevelopedPositive | none (Adobe RGB embedded) |
  | `35mm-colour/Edited.tif` | RGB U16 3000×2186 | — | DevelopedPositive | none |
  | `35mm-bw/*.tif` | Gray U8 | `OK`, `BAD_WITH_NEWTON` have a thumbnail | DevelopedPositive | AssumedGrayGamma22 |
  | `120-colour/BAD.tif`, `EDITED.tif` | RGB U8 | — | DevelopedPositive | none (Adobe RGB) |
  | `120-colour/OK_WITH_NEWTON.tif` | RGB U8 5445×6793 | — | DevelopedPositive | none (sRGB embedded) |
  | `120-bw/*.tif` | Gray U8 | — | DevelopedPositive | AssumedGrayGamma22 |
  | `souped-colour/*.tif` | RGB U8 | some two-page | DevelopedPositive | none |
  | `souped-bw/22 - …_2.tif` | Gray U8 23651×3021 | — | DevelopedPositive | AssumedGrayGamma22 |
  Also: each file's bytes are identical before and after the whole test run (hash every sample first and last).
- [ ] **Step 2:** Run on the Windows laptop: `cargo test --release -p pe-engine --test samples` → PASS. Fix reader gaps found here by adding a generated fixture that reproduces the layout to Task 4's matrix first, then fixing.
- [ ] **Step 3:** Add `--export <out.tif>` to `open_bench.rs`; run it on the laptop for `35mm-colour/Lots.tif`, `120-colour/BAD.tif`, `35mm-colour/64_Bit_HDRi_RAW.tif` and the 23,651 px strip, each with `--export`. There is no 120 HDRi RAW sample yet: synthesise one with `pe_testkit::hdri_raw(5400, 6800)` (about 300 MB) and benchmark that. Record every number against its target in `stage-1-results.md`; a miss is recorded as a miss with the number.
- [ ] **Step 4:** In the app on the laptop, time first-sharp-view and judge pan/zoom smoothness on the same files (enable egui's frame-time readout via a `--debug` flag); record. Measure the 2.5 GB memory target **here, in the running app** (Task Manager → Details: peak working set, plus shared GPU memory), with the synthetic 300 MB file open at 100% after panning across it, and again straight after switching to it from another large photo. `open_bench` cannot see GPU or UI memory.
  **Rapid switching *(B6)*:** with a folder holding the synthetic 300 MB file and the three largest samples, hold the right-arrow key for 20 seconds, then pan the photo that ends up open. Record: peak working set during the run (target: under the same 2.5 GB), working set 5 seconds after stopping (target: within 10% of the figure for that photo opened on its own), and time from releasing the key to a sharp view. Repeat while an export of the 300 MB file is running. Also run with `--debug`, which shows `WorkerStats`: `tiles_rendered` should stay small during the key-hold. *(Corrected 14 November: this said `tiles_skipped` should be large. It stays near 0, because tiles only wanted are dropped from the wanted list uncounted, and a photo's tiles are only asked for once it has loaded; see the results file, Task 17 → Windows.)*
  **First save *(R2-B5)*:** the first save for a scan also hashes the whole file. Record, for `Lots.tif` and the synthetic 300 MB file, the time from the first edit to the sidecar being on disk, and the time to close the window straight after a first edit. If either exceeds 3 seconds on the laptop, report it; do not move the hash off the save.
  **Checking *(R2-B5)*:** copy an edited scan and its sidecar with the modified time reset, open it, and record how long "Checking this scan…" shows.
  **Closing and switching mid-save *(B1)*:** on a OneDrive-synced folder (slow, lock-prone writes), rotate and close within the same second, ten times; reopen each time and confirm the rotation count is right.
- [ ] **Step 5:** cyanoneg check: export any scan with `For cyanoneg`, then in `Desktop\Claude\Cyanotype` run `python -m cyanoneg.pipeline <exported.tif> --profile linear`. Expected: completes without a colour-space error and writes a negative with the same pixel dimensions as the export. Record.
- [ ] **Step 6:** Mac checks (need `samples/` copied to the Mac; build with `cargo run --release -p pe-app`): repeat Step 2; open the same file in the app and in Preview side by side on the built-in display and confirm colours match (the on-screen follow-up to Task 1b's double-colour-management check: a visibly more saturated or flatter image in the app means the Metal layer is being converted by the OS); confirm crisp rendering at Retina scale and at 100%. Record.
- [ ] **Step 7:** Confirm CI is green on both platforms for the branch head. Update `README.md`. Commit: `test: sample checks, benchmarks and stage 1 results`.
- [ ] **Step 8:** Stage review with the user on both machines against the design's "done when" for stage 1: every sample opens correctly; the wide strip and the HDRi RAW work; memory and speed targets (or reported misses); a cyanoneg-ready export went through cyanoneg without Photoshop. On acceptance, merge `stage-1-foundation` to `main` and write the stage 2 plan.

---

## Coverage of the design (stage 1 row of section 15)

| Design item | Task |
|---|---|
| Workspace, CI on Mac + Windows, licence check | 1 |
| Display pass-through proven on both machines | 1b |
| TIFF reader, full matrix, IR page kept, real samples | 2, 3, 4, 6, 6b |
| Colour management in, display, out; assumed-profile and souped notices | 5, 7, 9, 13c |
| Tiled viewer with pyramid, zoom/pan, >16,384 px images | 6, 9, 13a, 13b |
| Film setup | 7, 14 |
| Edit document, undo | 7, 8, 14 |
| Sidecar with versions, autosave, backup, orphan re-link, read-only fallback | 12, 14 |
| Thumbnail strip, next/previous | 15 |
| 90° rotation | 7, 9, 14 |
| Export TIFF/JPEG, resize, metadata with filename pre-fill, presets incl. "For cyanoneg" | 10, 11, 16 |
| Memory and speed targets on the laptop | 6b, 9, 13b, 17 |
| Golden renders agreeing on Mac and Windows | 17 |
| Never modify the original | 11, 17 |

## Coverage of the independent review (2026-11-12)

| Finding | Where it is resolved | Pinned by |
|---|---|---|
| B1 Autosave identity and ordering | Task 14: `revision` / `saved_revision`, `SaveQueue` (one writer), close barrier | `saves_for_one_scan_run_in_submission_order`, `stale_ack_does_not_clear_newer_edits`, `switching_photo_keeps_the_pending_save`, `close_waits_for_everything_the_save_needs`; Task 17 step 4 |
| B2 Save after recovery | Task 12: `save` steps and rule; `ReplaceFileW` removed | `save_after_recovery_keeps_the_good_backup`, `fault_at_every_step_never_loses_the_last_good_copy` |
| B3 Temporary files | Global Constraints; Task 11 (export), Task 12 (sidecar), Task 16 (one export at a time, replace prompt) | `concurrent_exports_to_one_destination`, `cancel_removes_only_its_own_temp`, `scan_swapped_in_before_rename_is_refused`, `foreign_tmp_files_are_left_alone` |
| B4 Profile change reloads old document | Task 6 open order and `build_reduced`; Task 14 "Rebuilding the reduced levels" | `profile_change_before_first_autosave_is_kept`, `obsolete_rebuild_results_are_ignored`, `changes_that_need_a_rebuild` |
| B5 Input limits | Global Constraints; Task 3 (`limits`, validation at `open`), Task 6 (`scan_budget`), Task 12 (zip limits, `Sidecar::validate`), Task 15 (preview JPEG) | `huge_claim_in_a_tiny_file_is_refused`, `page_chain_is_bounded`, `reserve_refuses_past_the_budget`, `oversized_sidecar_entries_are_refused`, `invalid_contents_are_refused`, `oversized_preview_is_not_decoded` |
| B6 Unbounded background work | Global Constraints; Task 9 (`set_scan`), Task 13a (wanted list, in-flight cap, weak references, one load), Tasks 15 and 16 | `stale_tile_requests_are_skipped_not_rendered`, `in_flight_cap_holds`, `dropping_a_photo_frees_its_scan`, `second_load_waits_for_the_first_to_stop`, `cache_keeps_only_the_named_scan`; Task 17 step 4 |
| M1 Sampled fingerprint | Task 6 "Fingerprint" and "One opened source"; Task 12 fields; Task 14 "Is this still the same scan?". **Departs from the suggested fix; revised again after round 2 (R2-B5)** | `fingerprint_samples_the_middle`, `in_place_change_during_load_is_reported`, `open_decision_order` |
| M2 Tile seams | Task 9 gutter; Task 13a `tile_uv_rect`, unsnapped rectangles below 100%; Task 13b | `gutter_holds_the_neighbours_pixels`, `tiled_sampling_equals_continuous_sampling` |
| M3 Colour tolerance | Task 5 precision note, step 5 (measurement), out-of-range test; Task 11 | `working_space_keeps_out_of_range_values`, `resizer_keeps_overshoot`, `export_tiff16_matches_source` (per channel) |
| M4 Display profile on the frame loop | Task 13c | `display_profile_is_polled_off_thread_once_a_second` and the three tests after it |
| M5 Heal invalidation | Design 5.2 (stage 4; no stage 1 work) | to be pinned in the stage 4 plan |

## Coverage of the round 2 review (2026-11-12)

| Finding | Where it is resolved | Pinned by |
|---|---|---|
| R2-B1 Close and reopen barriers miss a save still preparing its preview | Task 14 "Saving": ownership passes inside `submit`; there is no preparation stage; the preview is made by the writer; reopen uses `latest_unsaved` | `submit_owns_the_snapshot_before_returning`, `close_waits_for_everything_the_save_needs`, `reopen_uses_the_unsaved_snapshot_not_the_disk`, `preview_failure_does_not_stop_the_save` |
| R2-B2 Revision scope ends when a photo is closed | Task 14: the queue orders by its own `seq` and keeps no per-scan history; revisions are compared only within one `PhotoId` | `first_edit_after_reopening_is_saved`, `ack_from_a_previous_opening_is_ignored`, `saves_for_one_scan_run_in_submission_order` |
| R2-B3 Failed rebuild has no safe rollback | Task 6 `build_reduced` (in memory, shares level 0); Task 14 "Rebuilding": a rebuild never changes the document, so nothing is rolled back; requested key tracked apart from displayed key; results matched by `RebuildId`; Task 9 cache key | `rebuild_action_table`, `failed_rebuild_changes_nothing_else`, `obsolete_rebuild_results_are_ignored`, `rebuild_result_after_a_version_switch`, `rotation_during_a_rebuild_does_not_restart_it`, `tiles_from_old_reduced_levels_are_not_reused` |
| R2-B4 Queued exports retain uncounted scans; release is assumed, not confirmed | Task 6 `ScanMemory` ledger and shared buffers; Task 13a load waits on the ledger; Task 16 exports hold `level0_only()` | `ledger_counts_and_releases`, `queued_exports_across_rebuilds_hold_one_level0`, `load_waits_until_memory_is_really_free`, `load_gives_up_if_memory_is_never_freed`, `tile_in_flight_delays_release_not_correctness` |
| R2-B5 Verification can overwrite the edits being checked; missing baseline accepted; "one snapshot" overstated | Task 6 "Fingerprint" table, `SourceFile`, `hash_source`; Task 14 `ScanMatch`, `may_persist`, baseline computed by the first save | `open_decision_order`, `every_check_result_leaves_checking`, `nothing_is_written_while_checking`, `missing_baseline_is_never_a_match`, `baseline_is_written_with_the_first_save`, `changed_unsampled_region_is_caught_on_reopen`, `replaced_file_is_not_mixed`, `in_place_change_during_load_is_reported`, `hash_source_is_bound_to_its_source` |
| R2-M1 Fallback save leaves the queue inconsistent | Task 14: fallback is decided by the writer inside one request; Task 12 `save_count` | `fallback_is_one_logical_save`, `return_to_the_scan_folder_retires_the_fallback` |
| R2-M2 Colour measurement range; wrong claim about values above 1 | Task 5 step 5 (full 16-bit sweep, both platforms, committed constants); corrected AP0 test | `working_space_keeps_out_of_range_values`, `measure_near_black_roundtrip`, `resizer_keeps_overshoot` (kept as a separate check) |
| R2-M3 Export sizes unvalidated | Task 11 `resolve_export`, `validate_spec`, JPEG buffer in the ledger; Task 16 presets | `export_size_validation`, `oversized_jpeg_is_refused_before_allocation`, `malformed_presets_are_dropped` |
| Note on B2: validate the main file alone | Task 12 `load_main_only` | `main_only_does_not_see_the_backup` |
| Note on B3: macOS explanation | Task 11 "Protecting the original" rewritten; timing claim removed; assumption stated | `link_at_destination_does_not_reach_the_scan` |
| Note on B5: checks must precede allocation in the real decoder | Task 3 step 4 | `hostile_headers_allocate_almost_nothing` |

## Coverage of the round 3 review (2026-11-12)

| Finding | Where it is resolved | Pinned by |
|---|---|---|
| R3-B1 `KeepAside` could remove the only backup that normal recovery uses | Task 12 `save` step 2: the backup is copied aside, never moved; it is replaced only by the ordinary backup steps of a later successful save | `start_again_over_a_damaged_file_stays_recoverable`, `fault_at_every_step_never_loses_the_last_good_copy` (fifth starting state), `other_lineage_is_kept_aside_once`, `retried_save_does_not_multiply_copies` |
| R3-B2 An acknowledgement did not say what was written | Task 14 `Saved::written`; `acknowledge` sets `last_saved` from it and ignores older acks entirely | `discard_after_an_overlapping_save_restores_what_was_written`, `older_ack_changes_nothing` |
| R3-M1 Decoded LZW strips were bounded per reader, not across readers | Task 4 strip gate; Task 6 `load_scan` waits; Task 15 thumbnails retry. Built with Task 4, so it is in place before thumbnails exist | `one_large_lzw_strip_at_a_time`, `small_strips_need_no_permit`, `load_waits_for_the_strip_gate`, `busy_thumbnail_is_retried_not_failed` |

## Found by the in-house checks of the round 2 revision (2026-11-12)

Before this revision went back to the outside reviewer it was read adversarially in-house, twice, looking for the same kind of gap between components. The first pass found twelve; the fixes for those were then read again, and that second pass found nine more, all in the paths those fixes had added (reload, setting files aside, a save refused because the file changed). A third pass confirmed those nine closed and found five more, again in the newest text; they are closed too, and are the last five rows of the table. The second set was closed mainly by **removing** mechanisms, not by adding rules: see "Design choices made to keep this small" in Task 14.

| Gap | Where it is closed | Pinned by |
|---|---|---|
| The background check could end without a result and leave an edited photo unable to be left or closed | Task 14: every result of `VerifyScan` leaves `Checking`; every `Unconfirmed` banner has *Discard my changes* | `every_check_result_leaves_checking` |
| A sidecar that was locked, or damaged with no backup, was treated as absent and then overwritten (beside the scan or in the fallback folder) | Task 12 `load` order and `save` step 0; Task 14 `choose_edits` table (`Unreadable` in either place) | `unreadable_is_not_missing_or_damaged`, `locked_sidecar_is_not_treated_as_missing`, `damaged_with_no_backup_needs_a_decision`, `choose_edits_table` |
| *Start again*'s "set the old file aside" was an instruction attached to a request: it could be dropped, applied twice (setting aside the new file), applied before a write that then failed, or be impossible in a folder that cannot be written | There is no such instruction any more. Task 12 `save` step `KeepAside` decides from the `lineage` it finds; Task 14 *Start again* only makes a new lineage; `supersedes` covers the unwritable folder | `other_lineage_is_kept_aside_once`, `same_lineage_is_never_kept_aside`, `start_again_survives_everything`, `start_again_in_an_unwritable_folder` |
| The fallback file was keyed by fingerprint alone, compared by `save_count` with unrelated files, and deleted | Task 12 `fallback_path` (path and fingerprint), `lineage`, `supersedes`; Task 14 `choose_edits`; the fallback file is renamed aside, never deleted | `fallback_belongs_to_one_path`, `fallback_path_depends_on_the_scan_path`, `choose_edits_table`, `return_to_the_scan_folder_retires_the_fallback` |
| A newer-format file with an older backup could open writable and be replaced | Task 12 `load` step 2 and `save` step 0 | `newer_format_is_never_bypassed`, `newer_main_with_older_backup_is_never_overwritten` |
| A main file that had gone missing, with its backup intact, opened as a fresh photo | Task 12 `load` step 1 | `lost_main_recovers_from_backup`, `lost_main_with_a_backup_is_recovered` |
| Edits made after asking to switch photo, during the load, were dropped | Task 14: the outgoing photo is frozen once it passes the gate; one gate on every path that drops a photo's state | `edit_during_a_pending_switch_is_not_lost`, `photo_released_for_memory_was_already_saved` |
| *Reload* with unsaved changes: blocked by the gate; or the changes came back trusted without being asked about; or were lost if the reload failed after the old photo was released; *Try again* on a locked file could overwrite the real edits | Task 14 "Leaving": a reload drops nothing so it does not go through the gate; carried changes always arrive `Unconfirmed(CarriedOver)`; `Session` holds a copy until the reopened photo is installed; a read-only photo carries nothing | `reload_carries_changes_and_asks`, `reload_is_not_blocked_by_the_gate`, `carried_changes_are_never_trusted_unasked`, `carried_changes_survive_a_failed_reload`, `reload_of_a_read_only_photo_reads_the_disk` |
| A save refused because the file had changed could be retried for ever, or handed back to a photo that did not know it was now the only holder of those edits | Task 14 "Saving": never retried; `take_back` makes the open photo dirty when the snapshot came from an earlier opening | `source_changed_failures_are_not_retried`, `source_changed_before_first_save`, `source_changed_for_a_snapshot_from_an_earlier_opening` |
| *Close without saving* did not say what happened to healthy saves still waiting | Task 14 "Closing": it gives up three named things and nothing else | `close_step_table`, `close_anyway_still_writes_healthy_saves` |
| (third pass) Keeping a damaged main file aside also moved its good backup away, undoing the first review's B2 fix; a retried save made a new copy each time | Task 12 `KeepAside`: a backup of the lineage being saved is never moved; an identical copy is not made twice | `recovered_backup_is_not_moved_aside`, `retried_save_does_not_multiply_copies` |
| (third pass) A refused save was handed back to a photo that was frozen and about to be dropped | Task 14: a frozen photo counts as not open; the snapshot stays held | `source_changed_while_frozen_stays_held` |
| (third pass) Carried changes landing on a read-only photo could be dropped by the only button offered | Task 14: they stay in `Session`'s slot; switching photo is refused and closing asks while it is held | `carried_changes_meet_a_locked_edits_file` |
| (third pass) A held snapshot reopened as trusted left the user with nothing to click | Task 14: the reopened photo takes a held snapshot over | `held_snapshot_is_taken_over_on_reopen` |
| A load could be refused memory part-way through, after allocating | Task 6: one grant up front, carved with `take`; Task 13a steps 1 to 3 | `grant_is_all_or_nothing`, `scan_bigger_than_the_budget_fails_at_once` |
| Reopening a file while its export ran made a second level 0, and exports could then pile up | Task 16: exports queue only within one `PhotoId`; closing asks about exports | `reopening_does_not_multiply_level0`, `export_queue_rules`, `close_with_an_export_running` |
| The tile cache used the heuristic fingerprint as pixel identity, and was emptied before a load that might fail | Task 9 `Scan::id` in the key; Task 13a `set_scan` on acceptance | `failed_load_does_not_empty_the_cache` |
| A failed rebuild was remembered for ever | Task 14 `RebuildState::action` forgets it when the user leaves that key | `rebuild_action_table`, `changes_that_need_a_rebuild` |
| The milestone tests would have re-implemented the app's glue instead of running it; adopting orphaned edits renamed a file outside the save queue | Task 14 `Session`; *Use them* touches no file | every **[S]** test; `orphan_is_adopted_without_touching_it` |

**What this history says about the plan.** Five readings (two outside, three in-house) have each found real gaps in whatever the previous revision added to the save, close, reopen and verification paths. That is the strongest evidence available that this part cannot be made reliably correct on paper, and it is why the first milestone exists: these paths are built first, alone, and judged by the tests above running on both platforms.

Not in stage 1 by design: tone tools, negative conversion (raw negatives display as scanned), healing (the sidecar reserves `heals/`), crop/straighten/flip, sharpening, printing, settings presets.

The `ImageSource` trait from design 6.1 is not introduced yet: with one reader it would be an abstraction with a single implementation. `pe-engine` touches the reader only inside `scan.rs` (`load_scan`, `peek_meta`, `quick_preview`), which is where the trait goes when a second reader (camera RAW) arrives. This is a deliberate deferral of a named design element.

Known limits accepted in stage 1: the `Linearizer` is approximate for LUT-based input profiles (views below 100% only); a 16-bit pure-gamma round trip is not bit-exact in near-black channels of saturated colours; a single-strip LZW file decodes with a transient the size of the strip.

Known limits accepted after the independent review:
- **Scan fingerprint (M1, R2-B5).** Accepting stored edits on open is a heuristic (sampled hash, length, modified time), not a verification. A change to a scan goes unnoticed if it keeps the file's length, touches none of the 34 sampled regions, and leaves the modified time equal to the stored one. The last condition does not need a tool that restores timestamps: any rewrite inside the filesystem's timestamp resolution (2 seconds on FAT) also satisfies it. Whenever the modified time does differ, the stored edits are neither overwritten nor exported until a whole-file hash has confirmed the scan or the user has decided.
- **Reading a scan while something else writes to it (R2-B5).** All reads of one open go through one handle, so two different files cannot be mixed, and a change of length or modified time during the read is reported. An in-place write that keeps both is not detected.
- **Export and other programs (B3).** The protection of the original assumes no other program is renaming or replacing the scan, the destination, or their folders while an export runs. A link placed at the destination cannot harm the scan. If another program makes the destination name the scan's own directory entry between the final check and the rename, the scan can be replaced on macOS; on Windows the open handle prevents it.
- **Limits are generous, not tight (B5).** `MAX_PIXELS` (500 MP) and `scan_budget` (a quarter of RAM) are set well above any scan the V600 can produce, to refuse nonsense rather than to ration normal use. A scan refused by them gets a plain message with the numbers.
