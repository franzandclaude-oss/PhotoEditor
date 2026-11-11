# Stage 1: Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A working app on Mac and Windows that opens every sample scan correctly, shows it colour-managed in a tiled viewer, browses a folder, keeps versions in a sidecar, rotates by 90°, and exports TIFF/JPEG (including a cyanoneg-ready file) without ever touching the original.

**Architecture:** A Cargo workspace in which the engine crates (`pe-io`, `pe-color`, `pe-engine`, `pe-sidecar`) know nothing about the UI or GPU and are tested headlessly. `pe-app` (egui on wgpu) turns user actions into new `EditDoc` values and displays finished 8-bit tiles. One CPU pipeline serves preview and export.

**Tech Stack:** Rust (stable, edition 2024), `tiff` + `weezl` (TIFF), `lcms2` (colour), `jpeg-encoder` / `zune-jpeg`, `zip`, `serde`/`serde_json`, `blake3`, `rayon`, `sysinfo`, `directories`, `eframe`/`egui` (wgpu backend), `rfd` (file dialogs), `thiserror`. GitHub Actions for CI.

**Spec:** `docs/superpowers/specs/2026-11-11-photo-editor-design.md` (sections 4, 5, 6, 11, 12.1, 13, 15 row 1). Sample facts: `docs/superpowers/specs/2026-11-09-photo-editor-requirements-in-progress.md`.

## Global Constraints

- The original scan is never opened for writing, never overwritten, never offered as an export target.
- `pe-io`, `pe-color`, `pe-engine`, `pe-sidecar` must not depend on `pe-app`, `egui`, `wgpu` or any windowing crate.
- No full-image `f32` buffer may exist at any time (preview, export or thumbnails). Float data exists only per tile or per row band.
- Dependencies: MIT / Apache-2.0 / BSD / zlib / CC0 only. No GPL/LGPL. Add each with `cargo add` (latest stable at the time) and commit `Cargo.lock`.
- Colour: working space is linear ProPhoto (ROMM) primaries, D50, `f32`, unbounded (no clamping until quantisation). Conversions use relative colorimetric with black-point compensation. All 8-bit output is dithered.
- Greyscale scans stay single-channel through the engine; they become RGB only at display/JPEG output.
- Performance targets, measured on the Windows laptop (8 GB): open 35mm 8-bit scan < 2 s; open ~300 MB 120 HDRi RAW < 6 s; pan/zoom ≥ 30 fps; export 120 frame as 16-bit TIFF < 30 s; peak memory with a 120 HDRi RAW open < 2.5 GB. A missed target is reported with the measured number, not relaxed.
- The UI thread never does pixel work or file I/O.
- User-facing errors are plain sentences saying what happened and what to do. No panic may reach the user from a bad file.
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

## File Structure

```
Cargo.toml                      workspace
rust-toolchain.toml
.github/workflows/ci.yml
crates/
  pe-testkit/src/lib.rs         TIFF fixture generator (dev-only)
  pe-io/src/
    lib.rs  error.rs
    tiff_read/{mod.rs,ifd.rs,pages.rs,pixels.rs}
    silverfast.rs               XMP → SilverFastInfo
    tiff_write.rs  jpeg_write.rs
    meta.rs                     ExportMeta, XMP builder, filename parser
  pe-color/src/{lib.rs,profiles.rs,transform.rs,quantize.rs}
  pe-engine/src/
    lib.rs  error.rs
    raster.rs  pyramid.rs  scan.rs  fingerprint.rs
    doc.rs  classify.rs  input_profile.rs  geometry.rs  history.rs
    cache.rs  render.rs
    resize.rs  export.rs
    examples/open_bench.rs
  pe-sidecar/src/{lib.rs,format.rs,store.rs,migrate.rs}
  pe-app/src/
    main.rs  app.rs  worker.rs
    view/{transform.rs,viewer.rs,gpu_tiles.rs}
    display_profile.rs  notices.rs  shortcuts.rs  autosave.rs
    panels/film_setup.rs  versions.rs
    strip/{listing.rs,thumbs.rs,ui.rs}
    export/{presets.rs,dialog.rs,folder_memory.rs}
```

---

### Task 1: Toolchain, workspace and CI

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml`, `.github/workflows/ci.yml`, `crates/*/Cargo.toml`, `crates/*/src/lib.rs` (empty), `crates/pe-app/src/main.rs`
- Modify: `.gitignore` (add `target/`)

**Interfaces:**
- Produces: workspace members `pe-testkit`, `pe-io`, `pe-color`, `pe-engine`, `pe-sidecar`, `pe-app`; command `cargo run -p pe-app`.

- [ ] **Step 1:** Rust is not installed on the Windows laptop (`cargo: command not found`). With the user's OK, install `rustup` (stable, MSVC host) and the Visual Studio C++ Build Tools (needed by Rust and by `lcms2-sys`). Verify: `cargo --version` prints a version.
- [ ] **Step 2:** Create branch `stage-1-foundation`. Create the workspace: `resolver = "3"`, `[workspace.package] edition = "2024"`, `license = "MIT"`, shared `[workspace.lints]` (clippy `unwrap_used = "deny"` outside tests). `rust-toolchain.toml`: `channel = "stable"`, components `rustfmt`, `clippy`. `[profile.dev] opt-level = 1` and `[profile.dev.package."*"] opt-level = 3` so debug builds are usable on large images.
- [ ] **Step 3:** `pe-app/src/main.rs`: an `eframe` window (wgpu backend) titled `PhotoEditor` showing the text `No photo open`. Run `cargo run -p pe-app`; expected: the window appears.
- [ ] **Step 4:** `ci.yml`: on push and pull request; matrix `windows-latest`, `macos-latest`; steps `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; cargo cache. (Private repo: macOS minutes bill at 10×, so no other triggers.)
- [ ] **Step 5:** `cargo test --workspace` → `0 passed` with no errors. Commit: `chore: workspace, toolchain and CI`.
- [ ] **Step 6:** Ask the user before the first `git push -u origin stage-1-foundation`. After pushing, expected: both CI jobs green.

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
pub fn pattern(x: u32, y: u32, c: u32, depth: &Depth) -> u16;
pub fn write_tiff(pages: &[PageSpec], endian: Endian) -> Vec<u8>;
/// The three-page SilverFast HDRi RAW layout: 16-bit RGB, an RGB thumbnail of (width/3 × height/3), 16-bit grey IR.
pub fn hdri_raw(width: u32, height: u32) -> Vec<u8>;
```
- `pattern` = `((x * 7 + y * 13 + c * 101) % 251) as u16`, scaled by 257 for `U16`.
- LZW uses `weezl` with MSB bit order and TIFF size switch. Predictor 2 differences each sample from the one to its left, per channel, in the sample's own width.

- [ ] **Step 1:** Write tests: `header_is_valid_for_both_endians` (bytes 0..4 are `II*\0` / `MM\0*`); `page_count_matches` (walk the IFD chain by hand, expect `pages.len()`); `uncompressed_single_strip_bytes_equal_pattern` (strip payload equals `pattern` values in file byte order).
- [ ] **Step 2:** Run `cargo test -p pe-testkit` → FAIL (not implemented).
- [ ] **Step 3:** Implement `write_tiff`, `pattern`, `hdri_raw` (page 3 photometric BlackIsZero; `hdri_raw` embeds an XMP packet copied in shape from the real sample: see Task 3 step 1).
- [ ] **Step 4:** Run → PASS. Commit: `test: TIFF fixture generator`.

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
#[derive(thiserror::Error)] pub enum IoError {
    #[error("This file can't be read ({0}).")] Read(String),
    #[error("This kind of TIFF isn't supported: {found}.")] Unsupported { found: String },
    #[error("The file appears to be damaged or incomplete.")] Truncated,
    #[error(transparent)] Os(#[from] std::io::Error) }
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

- [ ] **Step 1:** On a machine with `samples/`, dump TIFF tag 700 of `samples/35mm-colour/64_Bit_HDRi_RAW.tif` and record the exact element/attribute shape SilverFast uses for `Negative`, `Gamma`, `HDRScan`, `FilmType`. Put a trimmed copy (no personal data) in `crates/pe-io/tests/data/silverfast_hdri.xmp` and use the same shape in `pe_testkit::hdri_raw`.
- [ ] **Step 2:** Write tests:
  - `hdri_three_pages_get_roles`: `hdri_raw(64, 48)` → roles `[Image, Thumbnail, Infrared]`; `ir_page()` is index 2, `Gray`, `U16`, 64×48.
  - `two_page_silverfast_picks_full_res`: 100×80 RGB + 25×20 RGB → `image_page().index == 0`, second is `Thumbnail`.
  - `same_size_gray_next_to_gray_is_not_ir`: two 32×32 Gray U16 pages → no `ir_page()`.
  - `metadata_is_read`: ICC bytes round-trip exactly; `dpi == Some(300.0)`; `software == Some("SilverFast 9.2.6")`.
  - `silverfast_xmp_parsed`: the data file → `negative == Some(true)`, `gamma == Some(1.0)`, `hdr_scan == Some(true)`, `film_type == Some("<Standard>")`.
  - `xmp_without_silverfast_is_none`: an Adobe-only packet → `None`.
  - `cmyk_is_unsupported_with_reason`: hand-built CMYK header → `Unsupported { found }` where `found` contains `CMYK`.
  - `big_endian_parses`: `Endian::Big` fixture → same `PageInfo` as little-endian.
- [ ] **Step 3:** Run `cargo test -p pe-io --test structure` → FAIL.
- [ ] **Step 4:** Implement. Use the `tiff` crate's decoder to walk IFDs and read tags; `parse_silverfast_xmp` by plain string/regex extraction (no XML dependency), accepting `Yes`/`No` and numeric gamma.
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
}
```
- Uncompressed strips are read by seeking to `strip_offset + (y − strip_first_row) × row_bytes` and reading only the requested rows (this is the "stream, don't slurp" rule for Photoshop's 100 MB+ single strips). LZW strips are decoded whole, one strip at a time, with the most recently decoded strip cached so sequential row reads do not re-decode.

- [ ] **Step 1:** Write tests. A helper `check(spec, endian)` writes a 37×29 fixture, reads it in three uneven row bands, and asserts every sample equals `pattern(x, y, c)`.
  - `matrix_roundtrips`: `check` over every combination of `Depth {U8,U16}` × `Chan {Gray,Rgb}` × `Comp {None,Lzw,LzwPredictor2}` × `Strips {PerRow,Single,Rows(8)}` × `Endian {Little,Big}` (72 cases).
  - `single_strip_uncompressed_reads_only_requested_bytes`: wrap the cursor in a counting reader; 4000×3000 RGB U8 single strip; `read_rows(0, 1500, 2)`; bytes read after `open` ≤ `2 × 4000 × 3 + 4096`.
  - `ir_page_reads`: `hdri_raw(64, 48)`, `read_rows(2, 0, 48)` equals the pattern for a Gray U16 page.
  - `rows_out_of_range_is_error`: `read_rows(0, 29, 1)` → `IoError::Read`.
  - `truncated_file_is_an_error_not_a_panic` (Review Focus 1): for each of `Comp::None` and `Comp::Lzw`, cut the file to 60% length; `open` may succeed; reading the last row returns `Err(IoError::Truncated)` and does not panic.
  - `zero_byte_file_is_error`: empty input → `Err`, no panic.
- [ ] **Step 2:** Run `cargo test -p pe-io --test pixels` → FAIL.
- [ ] **Step 3:** Implement `read_rows`.
- [ ] **Step 4:** Run → PASS. Commit: `feat(io): TIFF pixel reading for all sample layouts`.

---

### Task 5: Colour (`pe-color`)

**Files:**
- Create: `crates/pe-color/src/{lib.rs,profiles.rs,transform.rs,quantize.rs}`
- Test: `crates/pe-color/tests/color.rs`

**Interfaces:**
- Produces:
```rust
#[derive(Clone)] pub struct IccProfile { /* Arc<[u8]> + parsed handle */ }
impl IccProfile {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ColorError>;
    pub fn bytes(&self) -> &[u8];           pub fn description(&self) -> String;
    pub fn is_gray(&self) -> bool;
    pub fn srgb() -> Self;        pub fn adobe_rgb() -> Self;   pub fn prophoto() -> Self;
    pub fn display_p3() -> Self;  pub fn gray_gamma22() -> Self;
    pub fn linear_adobe_rgb() -> Self;      pub fn linear_gray() -> Self;
}
pub enum Ch { Gray, Rgb }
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
pub fn quantize_u8(src: &[f32], dst: &mut [u8], x0: u32, row: u32, channels: u32);   // dithered; x0 = column of the first pixel
pub fn quantize_u16(src: &[f32], dst: &mut [u16]);                           // rounded
```
- Built-in profiles are constructed with lcms2 from published primaries/white/TRC (Adobe RGB gamma 563/256; ProPhoto gamma 1.8, D50; Display P3 with sRGB TRC). Grey working data is linear luminance (Y).
- `FromWorking` with `src_ch = Gray`, `dst_ch = Rgb` replicates grey to a neutral in the destination.
- Dither: add triangular noise of ±1 LSB from a hash of `(x, row, channel)` before rounding, so output is deterministic and tiles/row bands join invisibly.

- [ ] **Step 1:** Write tests:
  - `srgb_white_and_mid_grey`: sRGB u8 `[255,255,255]` → `[1,1,1]` ±1e-4; `[128,128,128]` → `[0.2159; 3]` ±1e-3.
  - `gray_gamma22_mid`: grey u8 `128` → `0.2195` ±1e-3.
  - `linear_profiles_are_identity_on_neutrals`: `linear_gray` u16 `32768` → `0.5` ±1e-4.
  - `wide_gamut_survives_roundtrip`: Adobe RGB u16 pure red → working → `FromWorking(adobe_rgb)` → `[1,0,0]` ±1e-3 (proves no clipping in the working space).
  - `out_of_gamut_is_clamped_only_at_output`: the same red through `FromWorking(srgb)` → every value within `0..=1`, red ≥ 0.99.
  - `embedded_profile_bytes_roundtrip`: `from_bytes(srgb().bytes())` describes itself as sRGB.
  - `garbage_profile_is_error`: `from_bytes(&[0u8; 64])` → `Err`.
  - `dither_preserves_mean`: 256×256 field of `100.5/255` → mean of output in `100.45..=100.55`, values only 100 or 101.
  - `dither_mean_of_exact_value`: field of `100.0/255` → every value in `99..=101`, mean in `99.95..=100.05`.
  - `dither_is_deterministic_and_position_based`: quantising a row in one call equals quantising its two halves separately with the right `x0`.
- [ ] **Step 2:** Run `cargo test -p pe-color` → FAIL.
- [ ] **Step 3:** Implement with the `lcms2` crate (float formats, relative colorimetric, black-point compensation flag). Transforms are `Send + Sync` and used per row band from `rayon`.
- [ ] **Step 4:** Run → PASS. Commit: `feat(color): ICC profiles, working-space transforms, dithered quantise`.

---

### Task 6: Raster, pyramid, scan loading, fingerprint (`pe-engine`)

**Files:**
- Create: `crates/pe-engine/src/{lib.rs,error.rs,raster.rs,pyramid.rs,scan.rs,fingerprint.rs}`
- Test: `crates/pe-engine/tests/scan.rs`

**Interfaces:**
- Consumes: `pe_io::{TiffSource, Samples, ScanMeta, Channels, SampleDepth}`, `pe_color::IccProfile`.
- Produces:
```rust
pub struct Raster { pub width: u32, pub height: u32, pub channels: u8, pub samples: Samples }
pub struct Pyramid { pub levels: Vec<Raster> }       // levels[0] is full resolution
impl Pyramid { pub fn level_for_zoom(&self, screen_px_per_image_px: f32) -> u8; }
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Fingerprint { pub file_len: u64, pub width: u32, pub height: u32, pub sample_hash: String }
pub struct Scan { pub path: PathBuf, pub image: Pyramid, pub ir: Option<Pyramid>,
    pub meta: ScanMeta, pub fingerprint: Fingerprint }
pub struct Progress<'a> { pub report: &'a (dyn Fn(f32) + Sync), pub cancel: &'a AtomicBool }
pub fn load_scan(path: &Path, lin: &Linearizer, p: &Progress) -> Result<Scan, EngineError>;
pub fn peek_meta(path: &Path) -> Result<(PageInfo, ScanMeta), EngineError>;  // header only, for classify-before-load and the strip
/// Per-value linearisation of the scan's encoding, so pyramid levels average in linear light.
pub struct Linearizer { /* u8/u16 → f32 table and inverse */ }
impl Linearizer { pub fn identity() -> Self; pub fn from_profile(p: &IccProfile) -> Self; }
pub fn fingerprint(path: &Path, width: u32, height: u32) -> std::io::Result<Fingerprint>;
#[derive(thiserror::Error)] pub enum EngineError { Io(#[from] pe_io::IoError), Color(#[from] pe_color::ColorError),
    #[error("Cancelled.")] Cancelled, /* later tasks add variants */ }
```
- Deviation from spec 4.3, permitted by spec section 18: each level is one contiguous buffer at native depth rather than a set of 512 px tile objects. Tiling applies to rendering and caching (Task 9).
- Levels: each is `ceil(w/2) × ceil(h/2)` of the previous, 2×2 box filter (edge pixels average what exists), stopping at the first level whose longer side is ≤ 512. Averaging converts through `Linearizer`.
- `level_for_zoom(z)`: the largest `L` with `2^L ≤ 1/z`, capped to the last level; `0` when `z ≥ 1`.
- `sample_hash`: blake3 hex of the first 1 MiB and last 1 MiB of the file (whole file if shorter).
- `load_scan` reads in bands of 256 rows, reports progress, checks `cancel` between bands, builds the IR pyramid with `Linearizer::identity()`.

- [ ] **Step 1:** Write tests:
  - `level_dimensions`: a 4569×3018 scan → 5 levels: 4569×3018, 2285×1509, 1143×755, 572×378, 286×189. A 23651×3021 scan → 7 levels ending 370×48.
  - `tiny_image_has_one_level`: 1×1 and 300×200 → `levels.len() == 1`.
  - `downsample_is_linear_light`: 2×2 sRGB U8 grey checkerboard `[0,255,255,0]` with `Linearizer::from_profile(&srgb())` → level-1 pixel `188` ±1 (a gamma-space average would give 128).
  - `level_for_zoom_values`: 5-level pyramid: `1.0→0`, `2.0→0`, `0.5→1`, `0.3→1`, `0.25→2`, `0.01→4`.
  - `load_hdri_fixture_has_ir`: `hdri_raw(600, 400)` written to a temp file → `scan.ir.is_some()`, IR level 0 is 600×400 one channel, image level 0 equals `pattern`.
  - `cancel_stops_load`: `cancel` preset to true → `Err(EngineError::Cancelled)`.
  - `fingerprint_changes_when_bytes_change`: flip one byte in the first MiB → different `sample_hash`; same file twice → equal.
- [ ] **Step 2:** Run `cargo test -p pe-engine --test scan` → FAIL.
- [ ] **Step 3:** Implement. `Linearizer::from_profile` transforms a neutral ramp through `ToWorking` and tabulates luminance; the inverse is a binary search on that monotonic table.
- [ ] **Step 4:** Run → PASS. Commit: `feat(engine): raster pyramid, scan loading, fingerprint`.

---

### Task 7: Edit document, film setup, input profile, geometry (`pe-engine`)

**Files:**
- Create: `crates/pe-engine/src/{doc.rs,classify.rs,input_profile.rs,geometry.rs}`
- Test: `crates/pe-engine/tests/doc.rs`

**Interfaces:**
- Produces:
```rust
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)] pub enum ScanType { DevelopedPositive, RawNegative, RawPositive }
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)] pub enum FilmKind { ColourNegative, BwNegative, Slide }
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FilmSetup { pub scan_type: ScanType, pub film: FilmKind, pub souped: bool }
#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Geometry { pub quarter_turns: u8 }           // 0..=3, clockwise
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum InputProfileChoice { Auto, Srgb, AdobeRgb, ProPhoto, DisplayP3, GrayGamma22, LinearAdobeRgb, File(PathBuf) }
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
- Consumes: `Scan`, `Pyramid`, `EditDoc`, `Geometry`, `resolve_input_profile`, `ToWorking`, `FromWorking`, `quantize_u8`.
- Produces:
```rust
pub const TILE: u32 = 512;
#[derive(Clone, Copy, PartialEq, Eq, Hash)] pub struct TileId { pub level: u8, pub tx: u32, pub ty: u32 }
pub fn cache_budget(total_ram_bytes: u64) -> u64;      // clamp(total / 8, 256 MiB, 4 GiB)
pub struct TileCache { /* byte-budgeted LRU, thread-safe */ }
impl TileCache {
    pub fn new(budget_bytes: u64) -> Self;
    pub fn get_or_insert<K: Hash + Eq + Send + 'static>(&self, key: K, bytes: usize,
        make: impl FnOnce() -> Arc<[f32]>) -> Arc<[f32]>;
    pub fn bytes_used(&self) -> u64;   pub fn clear(&self);
}
pub struct DisplayTile { pub id: TileId, pub width: u32, pub height: u32, pub rgba: Vec<u8> }
pub struct Renderer { /* Arc<Scan>, TileCache */ }
impl Renderer {
    pub fn new(scan: Arc<Scan>, cache_budget: u64) -> Self;
    /// Size of the image after geometry, at `level`.
    pub fn output_size(&self, doc: &EditDoc, level: u8) -> (u32, u32);
    pub fn tiles_in(&self, doc: &EditDoc, level: u8, x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<TileId>;
    /// Working-space tile in *source* orientation; cached, keyed by tile and input profile.
    pub fn working_tile(&self, doc: &EditDoc, id: TileId) -> Result<Arc<[f32]>, EngineError>;
    /// Finished 8-bit tile in *output* orientation, in the display profile, dithered.
    pub fn display_tile(&self, doc: &EditDoc, id: TileId, display: &IccProfile) -> Result<DisplayTile, EngineError>;
    /// One band of working-space rows in output orientation at level 0, for export. `out.len() == rows × out_w × channels`.
    pub fn working_rows(&self, doc: &EditDoc, y0: u32, rows: u32, out: &mut [f32]) -> Result<(), EngineError>;
    pub fn channels(&self) -> u8;
}
```
- Tiles are `TILE`-aligned; edge tiles are smaller. `display_tile` ids address the output-orientation grid; it gathers the source pixels it needs via `Geometry::source_of` from one or more cached working tiles.
- The cache key includes a hash of the resolved input profile bytes, so changing Film setup or input profile invalidates working tiles and changing rotation does not.

- [ ] **Step 1:** Write tests:
  - `cache_budget_values`: 8 GiB → 1 GiB; 32 GiB → 4 GiB; 1 GiB → 256 MiB.
  - `cache_evicts_least_recent_and_stays_under_budget`: budget of 3 tiles' bytes; insert 5; `bytes_used() ≤ budget`; the first key calls `make` again, the fifth does not.
  - `edge_tiles_are_partial`: 600×400 scan, level 0 → 2 tiles; second is 88×400.
  - `display_tile_matches_direct_transform`: sRGB U8 fixture, display = sRGB → `display_tile` RGB equals the source bytes ±1 (dither) for every pixel.
  - `grey_scan_renders_neutral_rgb`: Gray fixture → every display pixel has `r == g == b` ±1 and alpha 255.
  - `rotation_does_not_recompute_working_tiles`: render, rotate clockwise, render again → `make` count for working tiles unchanged (expose a test counter).
  - `rotated_display_tile_is_correct`: 600×400 pattern fixture, one clockwise turn → output 400×600; pixel `(x, y)` equals source `(y, 399−x)`.
  - `working_rows_equal_tiles`: `working_rows` for rows 500..530 equals the same rows assembled from `working_tile`s, for 0 and 1 quarter turns.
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
pub fn write_jpeg(file: File, opts: JpegWriteOpts, rgb8: &[u8]) -> Result<(), IoError>;
```
- TIFF: one strip per 64 rows; ICC in tag 34675; XMP in tag 700; `Copyright` in tag 33432; camera in `Model` (272); `Software = "PhotoEditor"`; resolution tags in inches. No metadata tags when `meta` is `None` or empty.
- XMP (only fields that are set): `dc:rights` = copyright; `dc:subject` = film stock; `dc:description` = `Film: <stock>`; `tiff:Model` = camera; `Iptc4xmpCore:Location` = location. Values are XML-escaped.
- JPEG: always RGB 8-bit (grey photos are replicated to RGB by the caller); ICC and XMP as APP segments; JFIF density from `ppi`. The whole 8-bit image is passed in one buffer (about 110 MB for a 120 frame; this is 8-bit, so the no-float-buffer rule holds).
- `parse_filename`: strip a trailing `_<digits>` as `frame`. Split the rest on `" - "`. Leading parts that are all digits or at most 3 characters are joined with `" - "` as `roll`. Of the remaining parts `r`: 3 or more → `film_stock`, `camera`, `location` (the rest joined with `" - "`); 2 → `film_stock`, `location`; 1 → `film_stock`. No `" - "` at all → only `frame`. Results are suggestions the user confirms; wrong guesses on irregular names are expected.

- [ ] **Step 1:** Write tests (`write.rs`), reading back with Task 3/4's reader:
  - `tiff16_rgb_roundtrip`: 70×130 pattern, LZW on and off → pixels identical; ICC bytes identical; `dpi == Some(360.0)`.
  - `tiff8_gray_roundtrip`.
  - `tiff_meta_written_and_omitted`: with meta → XMP contains `Kodak Gold 200` and the copyright string; with `None` → `meta().xmp.is_none()`.
  - `jpeg_has_icc_and_dimensions`: decode with `zune-jpeg` → 70×130, ICC chunk equals input bytes.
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
    pub fn new(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32, channels: u8) -> Self;
    pub fn push_row(&mut self, row: &[f32], emit: &mut dyn FnMut(&[f32]));
    pub fn finish(&mut self, emit: &mut dyn FnMut(&[f32]));
}
#[derive(Clone, PartialEq, Serialize, Deserialize)] pub enum ExportFormat { Tiff { sixteen_bit: bool, lzw: bool }, Jpeg { quality: u8 } }
#[derive(Clone, PartialEq, Serialize, Deserialize)] pub enum ExportSize { Original, LongEdgePx(u32), Print { long_edge_mm: f32, ppi: f32 } }
#[derive(Clone, PartialEq, Serialize, Deserialize)] pub enum OutputProfile { Source, Srgb, AdobeRgb, ProPhoto, DisplayP3, GrayGamma22, File(PathBuf) }
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSpec { pub format: ExportFormat, pub size: ExportSize, pub profile: OutputProfile,
    pub ppi: Option<f32>, pub meta: Option<ExportMeta> }
pub fn output_pixels(spec: &ExportSize, w: u32, h: u32) -> (u32, u32);
pub fn resolve_output_profile(spec: &ExportSpec, scan: &Scan, doc: &EditDoc) -> Result<IccProfile, EngineError>;
pub fn export(renderer: &Renderer, scan: &Scan, doc: &EditDoc, spec: &ExportSpec,
    dest: &Path, p: &Progress) -> Result<(), EngineError>;
// new EngineError variants:
//   #[error("That would overwrite your original scan. Choose a different name or folder.")] WouldOverwriteScan
//   #[error("Couldn't save to {0}. Check the disk has space and the folder can be written to.")] SaveFailed(PathBuf)
```
- `output_pixels`: `Original` → unchanged; `LongEdgePx(n)` → long side `n`, other side rounded; `Print` → long side `round(long_edge_mm / 25.4 × ppi)`.
- `resolve_output_profile`: JPEG → always sRGB. TIFF `Source` → the embedded profile if any; otherwise Adobe RGB (colour) or Gray Gamma 2.2 (grey). A grey scan with an RGB choice exports as neutral RGB; an RGB scan with `GrayGamma22` is an error (B&W conversion arrives in stage 2).
- `export` writes to `<dest>.part` in the destination folder, then renames. On any error or cancel the `.part` file is deleted. It refuses when `dest` and `scan.path` are the same file (compare canonical paths, case-insensitively on Windows and macOS). Row bands of 64 rows are rendered in parallel and written in order.
- Print `ppi` (or `spec.ppi`) is written to the file's resolution tag.

- [ ] **Step 1:** Write tests:
  - `resize_identity_is_exact`; `resize_keeps_flat_field_flat` (constant 0.37 in, every output 0.37 ±1e-5, for 1000×700 → 333×233 and → 1500×1050); `resize_emits_exact_row_count`.
  - `output_pixels_values`: `Print { 200.0, 360.0 }` on 6000×4000 → (2835, 1890); `LongEdgePx(2048)` on 4500×3000 → (2048, 1365); `Original` unchanged.
  - `export_tiff16_matches_source`: 16-bit Adobe RGB pattern fixture, `Original`, `Source` → exported pixels equal the source ±1 of 65535; ICC is Adobe RGB.
  - `export_keeps_8bit_source_precision`: 8-bit sRGB fixture → 16-bit TIFF values equal `source × 257` ±2.
  - `export_respects_rotation`: one clockwise turn → output dimensions swapped and corner pixels match `source_of`.
  - `export_jpeg_is_srgb`: Adobe RGB fixture → JPEG ICC describes sRGB.
  - `untagged_grey_exports_gray_gamma22`; `raw_colour_source_exports_adobe_rgb`.
  - `refuses_to_overwrite_scan`: `dest == scan.path`, and the same path in different case → `Err(WouldOverwriteScan)`; the scan's bytes are unchanged.
  - `failed_export_leaves_no_partial_file` (Review Focus 3): destination folder does not exist → `Err(SaveFailed)`; cancel mid-export → `Err(Cancelled)` and neither `dest` nor `dest.part` exists.
  - `export_to_unicode_path` (Review Focus 2): dest `tmp/Søup — Copy (2)/été_1.tif` → file exists and reads back.
  - `cyanoneg_shape`: `Tiff { sixteen_bit: true, lzw: false }`, `Srgb`, `Print { 200.0, 360.0 }` → 16-bit, ICC sRGB, `dpi == Some(360.0)`, long side 2835.
- [ ] **Step 2:** Run `cargo test -p pe-engine --test export` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(engine): streaming resize and export`.

---

### Task 12: Sidecar (`pe-sidecar`)

**Files:**
- Create: `crates/pe-sidecar/src/{lib.rs,format.rs,store.rs,migrate.rs}`
- Test: `crates/pe-sidecar/tests/sidecar.rs`

**Interfaces:**
- Consumes: `pe_engine::{EditDoc, Fingerprint}`, `pe_io::ExportMeta`.
- Produces:
```rust
pub const FORMAT_VERSION: u32 = 1;
#[derive(Clone, PartialEq, Serialize, Deserialize)] pub struct Version { pub name: String, pub doc: EditDoc }
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Sidecar { pub format_version: u32, pub fingerprint: Fingerprint,
    pub versions: Vec<Version>, pub current: usize, pub export_meta: ExportMeta }
impl Sidecar {
    pub fn new(fingerprint: Fingerprint, doc: EditDoc) -> Self;   // one version named "Version 1"
    pub fn add_version(&mut self, name: &str) -> usize;           // copy of current; becomes current
    pub fn rename_version(&mut self, i: usize, name: &str);
    pub fn delete_version(&mut self, i: usize) -> Result<(), SidecarError>;  // refuses the last one
    pub fn current_doc(&self) -> &EditDoc;
}
pub fn sidecar_path(scan: &Path) -> PathBuf;                      // "<scan filename>.pedit"
pub fn fallback_path(data_dir: &Path, fp: &Fingerprint) -> PathBuf;
pub enum Loaded { Ok(Sidecar), RecoveredFromBackup(Sidecar) }
pub fn load(path: &Path) -> Result<Loaded, SidecarError>;
pub fn save(path: &Path, sidecar: &Sidecar, preview_jpeg: Option<&[u8]>) -> Result<(), SidecarError>;
pub fn load_preview(path: &Path) -> Option<Vec<u8>>;
pub fn find_orphan(folder: &Path, fp: &Fingerprint) -> Option<PathBuf>;
pub fn matches(sidecar: &Sidecar, fp: &Fingerprint) -> bool;
#[derive(thiserror::Error)] pub enum SidecarError {
    #[error("These edits were made by a newer version of PhotoEditor. Update the app to open them.")] TooNew,
    #[error("The edits file is damaged and no backup could be read.")] Corrupt,
    #[error("A photo must keep at least one version.")] LastVersion,
    #[error(transparent)] Os(#[from] std::io::Error) }
```
- Container: a zip holding `edit.json`, an empty `heals/` directory entry (reserved for stage 4), and `preview.jpg` when given.
- `save`: write `<path>.tmp`, flush and sync, rename the existing file to `<path>.bak`, rename `.tmp` into place. If any step fails, the existing file is still in place and the error is returned.
- `load`: unreadable or invalid main file → try `<path>.bak` → `RecoveredFromBackup`. `format_version > FORMAT_VERSION` → `TooNew`. Older versions go through `migrate::upgrade(serde_json::Value, from) -> Value` (an identity for v1, with the dispatch in place).
- `find_orphan`: a `*.pedit` in `folder` whose scan (the name without `.pedit`) does not exist and whose stored fingerprint equals `fp`.

- [ ] **Step 1:** Write tests:
  - `roundtrip_with_preview`: save then load → equal `Sidecar`; `load_preview` returns the same bytes.
  - `path_is_scan_name_plus_pedit`: `a/Roll 14_19.tif` → `a/Roll 14_19.tif.pedit`.
  - `sidecar_path_handles_unicode_and_parens` (Review Focus 2): `10 - Fujichrome Provia - RR_14 - Copy (2).tif` and `Søup — été.tif` save and load.
  - `second_save_creates_bak`: after two saves `.bak` holds the first.
  - `corrupt_main_recovers_from_bak`: overwrite the main file with garbage → `RecoveredFromBackup` with the first save's content.
  - `corrupt_without_bak_is_error`: → `Err(Corrupt)`.
  - `failed_save_leaves_previous_sidecar_intact` (Review Focus 3): make the target read-only (or hold it open exclusively on Windows), `save` → `Err`; `load` still returns the previous content; no `.tmp` remains.
  - `newer_format_is_refused`: `format_version: 999` → `Err(TooNew)`.
  - `versions`: `add_version("B&W")` → 2 versions, current 1, docs equal; editing version 1's doc leaves version 0 unchanged; `delete_version` on the only version → `Err(LastVersion)`.
  - `fingerprint_mismatch_is_reported` (Review Focus 4): `matches` is false when `sample_hash` differs.
  - `orphan_is_found_by_fingerprint`: sidecar for `old.tif` (no such file), scan now `new.tif` with the same fingerprint → `find_orphan` returns the old sidecar path; returns `None` when `old.tif` still exists.
- [ ] **Step 2:** Run `cargo test -p pe-sidecar` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS. Commit: `feat(sidecar): versioned sidecar with atomic save and backup`.

---

### Task 13: App shell, worker and viewer (`pe-app`)

**Files:**
- Create: `crates/pe-app/src/{app.rs,worker.rs,display_profile.rs,notices.rs,shortcuts.rs}`, `crates/pe-app/src/view/{transform.rs,viewer.rs,gpu_tiles.rs}`
- Modify: `crates/pe-app/src/main.rs`
- Test: inline `#[cfg(test)]` in `transform.rs`, `worker.rs`, `gpu_tiles.rs`

**Interfaces:**
- Consumes: `load_scan`, `peek_meta`, `Linearizer`, `Renderer`, `EditDoc`, `classify`, `resolve_input_profile`, `Notice`, `cache_budget`.
- Produces:
```rust
// view/transform.rs — pure maths, no egui types
pub struct ViewTransform { pub zoom: f32, pub offset: [f32; 2] }   // zoom = physical screen pixels per image pixel; offset = image origin in screen pixels
impl ViewTransform {
    pub fn fit(image: [u32; 2], viewport: [f32; 2]) -> Self;
    pub fn actual_pixels(image: [u32; 2], viewport: [f32; 2], pixels_per_point: f32) -> Self;
    pub fn zoom_about(&mut self, cursor: [f32; 2], factor: f32);   // the image point under the cursor stays put
    pub fn pan(&mut self, delta: [f32; 2]);
    pub fn visible_image_rect(&self, viewport: [f32; 2], image: [u32; 2]) -> [u32; 4];  // x0,y0,x1,y1 clamped
}
// worker.rs
pub struct Generation(pub u64);
pub enum Job { Load { path: PathBuf }, Tile { generation: u64, doc: Arc<EditDoc>, id: TileId } }
pub enum Done { Loaded(Result<LoadedPhoto, String>), LoadProgress(f32), Tile { generation: u64, tile: DisplayTile } }
pub struct Worker { /* rayon pool + channels */ }
impl Worker { pub fn submit(&self, job: Job); pub fn poll(&self) -> Vec<Done>; pub fn cancel_load(&self); }
pub fn is_current(result_generation: u64, current: u64) -> bool;
// gpu_tiles.rs
pub fn texture_budget(total_ram_bytes: u64) -> u64;    // clamp(total / 32, 128 MiB, 1 GiB)
pub struct GpuTiles { /* LRU of egui TextureHandle keyed by (generation, TileId) */ }
// display_profile.rs
pub fn display_profile(frame: &eframe::Frame) -> IccProfile;      // falls back to sRGB
// app.rs
pub struct LoadedPhoto { pub scan: Arc<Scan>, pub renderer: Arc<Renderer>, /* sidecar state added in Task 14 */ }
```
- The generation number increases whenever the current `EditDoc` or the display profile changes; results from older generations are dropped on arrival and their textures freed.
- Drawing: for the current zoom pick `level_for_zoom`; request missing visible tiles; while they are pending draw the nearest coarser tiles already on the GPU. Texture filter: nearest at zoom ≥ 1, linear below.
- Display profile: Windows via `GetICMProfileW` for the window's monitor; macOS via `NSScreen.colorSpace.ICCProfileData`. Re-query when the window moves to another monitor. On macOS the Metal layer's colour space must be left unset so the OS does not convert our already display-referred pixels a second time (verified in Task 17).
- Controls: Open (toolbar button, Ctrl/Cmd+O, drag-and-drop of a `.tif`/`.tiff`); Ctrl/Cmd+0 fit; Ctrl/Cmd+1 100%; Ctrl/Cmd+`+`/`−` and scroll wheel zoom about the cursor; Space-drag and middle-drag pan. Zoom range: fit/4 to 16×.
- Notices (`notices.rs`): `Notice` → badge text, shown persistently in the top bar. Exact copy: `AssumedSrgb` → "No colour profile in this file. Showing it as sRGB."; `AssumedGrayGamma22` → "No colour profile in this file. Showing it as standard greyscale (gamma 2.2)."; `AssumedLinearAdobeRgb` → "Raw scan with no colour profile. Showing it as Adobe RGB."; `RawNegativeNotConverted` → "This is a raw negative. Converting negatives arrives in a later version; for now it is shown as scanned."
- Load failures show the `IoError`/`EngineError` text in a dismissible banner; the previous photo stays open.

- [ ] **Step 1:** Write tests:
  - `fit_centres_and_contains`: 4500×3000 in 1200×900 → zoom `0.2667` ±1e-3, image centred.
  - `zoom_about_keeps_cursor_point`: image point under cursor identical before and after, ±0.5 px.
  - `visible_rect_is_clamped`: panned far off → rect within image bounds, possibly empty.
  - `wide_strip_fit`: 23651×3021 in 1920×900 → zoom ≈ 0.0812; `level_for_zoom` picks level 3.
  - `stale_generation_is_dropped`: `is_current(3, 4) == false`, `is_current(4, 4) == true`.
  - `texture_budget_values`: 8 GiB → 256 MiB; 32 GiB → 1 GiB.
  - `gpu_tiles_evicts_to_budget` (using a fake texture allocator).
- [ ] **Step 2:** Run `cargo test -p pe-app` → FAIL. **Step 3:** Implement the pure parts; run → PASS.
- [ ] **Step 4:** Implement the window, worker thread pool, viewer and display profile lookup. Manual check on Windows with `samples/`: open `35mm-colour/Few.tif` (sharp, correct colour), `35mm-bw/OK.tif` (greyscale notice), `35mm-colour/64_Bit_HDRi_RAW.tif` (raw-negative notice, dark orange image), `souped-bw/22 - Kodak Kodachrome…_2.tif` (23,651 px strip pans and zooms); a text file renamed `.tif` shows an error banner and the app stays open.
- [ ] **Step 5:** Commit: `feat(app): window, background rendering, tiled colour-managed viewer`.

---

### Task 14: Film setup, rotation, undo, versions, autosave (`pe-app`)

**Files:**
- Create: `crates/pe-app/src/{autosave.rs,versions.rs}`, `crates/pe-app/src/panels/film_setup.rs`, `crates/pe-app/src/export/folder_memory.rs`
- Modify: `crates/pe-app/src/{app.rs,shortcuts.rs}`
- Test: inline in `autosave.rs`, `folder_memory.rs`, `app.rs` (state logic only)

**Interfaces:**
- Consumes: `History<EditDoc>`, `Sidecar`, `sidecar::{load, save, sidecar_path, fallback_path, find_orphan, matches}`, `classify`, `Geometry`.
- Produces:
```rust
// app.rs
pub struct PhotoState { pub sidecar: Sidecar, pub sidecar_path: PathBuf, pub histories: Vec<History<EditDoc>>,
    pub dirty: bool, pub on_disk: bool, pub scan_changed: bool }
impl PhotoState {
    pub fn open(scan: &Scan, channels: Channels, data_dir: &Path, folder_default: Option<&FilmSetup>) -> (Self, OpenOutcome);
    pub fn doc(&self) -> &Arc<EditDoc>;
    pub fn edit(&mut self, f: impl FnOnce(&mut EditDoc));          // commit + mark dirty
    pub fn undo(&mut self) -> bool;  pub fn redo(&mut self) -> bool;
    pub fn switch_version(&mut self, i: usize);
}
pub enum OpenOutcome { Fresh, Loaded, RecoveredFromBackup, OrphanFound(PathBuf), ScanChanged, NewerApp }
// autosave.rs
pub struct Debounce { /* */ }
impl Debounce { pub fn new(delay: Duration) -> Self; pub fn touch(&mut self, now: Instant);
    pub fn due(&mut self, now: Instant) -> bool; }
// export/folder_memory.rs
#[derive(Default, Serialize, Deserialize)]
pub struct FolderMemory { pub film: Option<FilmSetup>, pub meta: ExportMeta }
pub fn load_folder_memory(config_dir: &Path, folder: &Path) -> FolderMemory;
pub fn save_folder_memory(config_dir: &Path, folder: &Path, m: &FolderMemory) -> std::io::Result<()>;
```
- **No sidecar file is created until the first edit** (`on_disk == false` and `dirty == false` → nothing written), so merely looking at a scan leaves its folder untouched.
- Autosave: 500 ms after the last change; also flushed before switching photo, switching version, and on window close. The save runs on the worker, includes a 256 px `preview.jpg` (sRGB, rendered from the smallest sufficient pyramid level), and a failure shows a banner with the `SidecarError`/OS text while keeping `dirty == true` to retry. If the scan's folder cannot be written, fall back to `fallback_path(app data dir)` and show: "This folder can't be written to, so your edits are being kept in the app's own folder instead."
- `OpenOutcome` banners: `RecoveredFromBackup` → "The edits file was damaged. The last good copy was restored."; `OrphanFound` → "Edits were found for this photo under a different name." with buttons *Use them* (renames the sidecar) / *Ignore*; `ScanChanged` → "This scan has changed since these edits were made." with *Keep edits* / *Start again* (old sidecar kept as `.bak`); `NewerApp` → the `TooNew` text, and the photo opens read-only (no saving).
- Film setup panel: three controls (Scan type, Film, Souped) bound to `EditDoc.film`; an Input profile drop-down bound to `EditDoc.input_profile` (`Auto` shows the resolved profile's description). Changing Film or Souped also updates `FolderMemory.film` for the scan's folder.
- Rotate: toolbar buttons and Ctrl/Cmd+`]` / Ctrl/Cmd+`[` (clockwise / anticlockwise). Undo/redo: Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z. After rotation the view re-fits.
- Versions (top bar): drop-down of names; *New version* (copies current; asks for a name, default `Version N`); *Rename*; *Delete* (disabled when only one). Each version has its own `History`; undo never crosses versions.

- [ ] **Step 1:** Write tests:
  - `debounce_fires_once_after_quiet_period`: touches at 0, 100, 200 ms → `due(600)` false, `due(701)` true, then false again.
  - `fresh_open_writes_nothing`: `PhotoState::open` on a scan with no sidecar → `Fresh`; `on_disk == false`, `dirty == false`; folder listing unchanged.
  - `edit_marks_dirty_and_undo_restores`: `edit(rotate)` → `dirty`, `quarter_turns == 1`; `undo` → 0.
  - `versions_have_separate_histories`: rotate in version 0; add version; rotate again in version 1; switch to 0; `undo` → version 0 at 0 turns, version 1 still at 2.
  - `scan_changed_outcome`: sidecar with a different fingerprint → `ScanChanged`.
  - `folder_memory_roundtrip_and_isolated_per_folder`.
- [ ] **Step 2:** Run `cargo test -p pe-app` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS.
- [ ] **Step 5:** Manual check: open a sample, confirm no `.pedit` appears; rotate → `.pedit` appears within a second; close and reopen → still rotated; make a version "B&W", rotate it differently, switch between the two; delete the `.pedit` and put garbage in its place with a valid `.bak` → recovery banner.
- [ ] **Step 6:** Commit: `feat(app): film setup, rotation, undo, versions, autosaved sidecar`.

---

### Task 15: Thumbnail strip (`pe-app`)

**Files:**
- Create: `crates/pe-app/src/strip/{listing.rs,thumbs.rs,ui.rs}`
- Modify: `crates/pe-app/src/{app.rs,worker.rs}`
- Test: inline in `listing.rs`, `thumbs.rs`

**Interfaces:**
- Consumes: `peek_meta`, `TiffSource::read_rows`, `sidecar::{sidecar_path, load_preview}`, `ToWorking`, `FromWorking`.
- Produces:
```rust
// listing.rs
pub fn list_scans(folder: &Path) -> Vec<PathBuf>;            // *.tif / *.tiff, case-insensitive, natural order
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering;  // digit runs compare as numbers, case-insensitive
pub fn neighbour(list: &[PathBuf], current: &Path, step: i32) -> Option<PathBuf>;
// thumbs.rs
pub const THUMB_LONG_EDGE: u32 = 256;
pub enum Thumb { Ready { width: u32, height: u32, rgba: Vec<u8> }, Unreadable }
pub fn thumb_cache_key(path: &Path, len: u64, modified: SystemTime, sidecar_modified: Option<SystemTime>) -> String;
pub fn make_thumb(path: &Path, cache_dir: &Path) -> Thumb;
```
- `make_thumb` source, in order: (1) the sidecar's `preview.jpg` if a sidecar exists (the edited look); (2) the scan's `Thumbnail` page; (3) the `Image` page read with row and column subsampling (every Nth row via `read_rows`, never the whole image in memory at once). (2) and (3) go through the resolved input profile to sRGB. Results are cached as JPEG in the app cache dir under `thumb_cache_key`. Any error → `Thumb::Unreadable` (drawn as a grey tile with the file name).
- Jobs run at low priority on the worker, visible thumbnails first; the strip scrolls horizontally, highlights the open photo, and shows names beneath.
- Left/Right arrow keys and strip clicks open the neighbour; the current photo's sidecar is flushed first; an in-flight load is cancelled.
- The folder is re-listed when the app regains focus.

- [ ] **Step 1:** Write tests:
  - `strip_lists_only_tiffs_in_natural_order` (Review Focus 5): folder with `a_10.tif`, `a_2.TIF`, `a_1.tiff`, `x.jpg`, `a_1.tiff.pedit`, `notes.txt`, a subfolder → `[a_1.tiff, a_2.TIF, a_10.tif]`.
  - `natural_cmp_cases`: `"RR_5" < "RR_14" < "RR_29"`; `"b" > "A"`.
  - `neighbour_stops_at_ends`: step −1 from the first → `None`.
  - `thumb_from_thumbnail_page`: `hdri_raw(1200, 800)` (thumbnail page 400×266) → `Ready`, 256×170 ±1; a thumbnail page smaller than 256 px is used at its own size, never enlarged.
  - `thumb_from_subsampled_image`: single-page 4000×3000 fixture → `Ready`, 256×192; peak allocation stays under 8 MB (count bytes requested from `read_rows`).
  - `thumb_prefers_sidecar_preview`: a sidecar with a solid red `preview.jpg` → thumb is red.
  - `unreadable_file_gets_placeholder` (Review Focus 5): zero-byte `.tif`, and a CMYK header → `Thumb::Unreadable`, no panic.
  - `cache_key_changes_with_sidecar_mtime`.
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
pub fn load_presets(dir: &Path) -> Vec<ExportPreset>;          // builtins first, then user files by name
pub fn save_preset(dir: &Path, p: &ExportPreset) -> std::io::Result<()>;
pub fn default_filename(scan: &Path, version_name: &str, version_count: usize, p: &ExportPreset) -> String;
// dialog.rs
pub fn initial_meta(sidecar_meta: &ExportMeta, folder: &ExportMeta, guess: &FilenameGuess) -> (ExportMeta, bool /*from filename*/);
```
- Built-in presets (exact values):
  | Name | Format | Size | Profile | ppi | Suffix |
  |---|---|---|---|---|---|
  | `TIFF 16-bit (print / archive)` | TIFF 16-bit, LZW | Original | Source | — | `` |
  | `JPEG (web / phone)` | JPEG quality 90 | LongEdgePx(2048) | sRGB | — | `` |
  | `For cyanoneg` | TIFF 16-bit, no LZW | Print { long_edge_mm: 200, ppi: 360 } | sRGB | 360 | `_cyanoneg` |
- User presets are JSON files in `Documents/PhotoEditor/Export Presets/`; built-ins cannot be overwritten or deleted.
- `default_filename`: `<scan stem><" - " + version name, only if more than one version><suffix>.<tif|jpg>`. The dialog's folder defaults to the last export folder used for this scan's folder, else an `Exports` subfolder beside the scan (created on export).
- Dialog (Ctrl/Cmd+E, top-bar button): preset list; format, size (with live resulting pixel dimensions from `output_pixels`), profile, quality; a *Details* section with the four optional metadata fields and a tick-box "Include these details in the file" (default off until any field has been filled for this folder). When all four are empty and `parse_filename` returns something, the fields are pre-filled and labelled "Suggested from the file name. Check before exporting."; the values are only stored once the user exports or edits them. Stored to the sidecar's `export_meta` and to `FolderMemory.meta`.
- Export runs on the worker with a progress bar and Cancel; success shows "Exported to <path>" with a *Show in folder* button; errors show the `EngineError` text. The dialog blocks choosing the scan itself as the destination (and `export` refuses regardless).

- [ ] **Step 1:** Write tests:
  - `builtin_values`: the three presets match the table exactly.
  - `user_presets_roundtrip_and_sort`; `builtin_names_cannot_be_saved_over` (`save_preset` with a built-in name → `Err`).
  - `default_filename_cases`: one version, TIFF preset → `Roll 14_19.tif`; one version, cyanoneg preset → `Roll 14_19_cyanoneg.tif`; two versions, current `B&W`, JPEG preset → `Roll 14_19 - B&W.jpg`.
  - `initial_meta_precedence`: sidecar values win over folder values, which win over the filename guess; the flag is true only when the guess was used.
- [ ] **Step 2:** Run `cargo test -p pe-app export` → FAIL. **Step 3:** Implement. **Step 4:** Run → PASS.
- [ ] **Step 5:** Manual check: export `120-colour/BAD.tif` with each built-in preset; reopen the TIFFs in the app; confirm the JPEG opens in the OS viewer with sane colour; fill in Details and confirm they show in the file's properties.
- [ ] **Step 6:** Commit: `feat(app): export dialog, presets incl. cyanoneg, embedded details`.

---

### Task 17: Sample checks, benchmarks and stage acceptance

**Files:**
- Create: `crates/pe-engine/tests/samples.rs`, `crates/pe-engine/examples/open_bench.rs`, `docs/superpowers/plans/2026-11-11-stage-1-results.md`
- Modify: `README.md` (status line; how to run)

**Interfaces:**
- Consumes: everything above.
- Produces: `cargo test -p pe-engine --test samples` (skips with a printed note when `samples/` or `PE_SAMPLES` is absent); `cargo run --release -p pe-engine --example open_bench -- <file> [--export <out.tif>]` printing load seconds, export seconds and peak resident memory.

- [ ] **Step 1:** Write `samples.rs`. For every file under `samples/`: `load_scan` succeeds, `classify` + `resolve_input_profile` give the expected result, and a level-2 display tile renders. Expected table:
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
- [ ] **Step 3:** Write `open_bench.rs`; run it on the laptop for `35mm-colour/Lots.tif`, `120-colour/BAD.tif`, `35mm-colour/64_Bit_HDRi_RAW.tif` and the 23,651 px strip, each with `--export`. There is no 120 HDRi RAW sample yet: synthesise one with `pe_testkit::hdri_raw(5400, 6800)` (about 300 MB) and benchmark that. Record every number against its target in `stage-1-results.md`; a miss is recorded as a miss with the number.
- [ ] **Step 4:** In the app on the laptop, time first-sharp-view and judge pan/zoom smoothness on the same files (enable egui's frame-time readout via a `--debug` flag); record.
- [ ] **Step 5:** cyanoneg check: export any scan with `For cyanoneg`, then in `Desktop\Claude\Cyanotype` run `python -m cyanoneg.pipeline <exported.tif> --profile linear`. Expected: completes without a colour-space error and writes a negative with the same pixel dimensions as the export. Record.
- [ ] **Step 6:** Mac checks (need `samples/` copied to the Mac; build with `cargo run --release -p pe-app`): repeat Step 2; open the same file in the app and in Preview side by side on the built-in display and confirm colours match (this is the double-colour-management check: a visibly more saturated or flatter image in the app means the Metal layer is being converted by the OS); confirm crisp rendering at Retina scale and at 100%. Record.
- [ ] **Step 7:** Confirm CI is green on both platforms for the branch head. Update `README.md`. Commit: `test: sample checks, benchmarks and stage 1 results`.
- [ ] **Step 8:** Stage review with the user on both machines against the design's "done when" for stage 1: every sample opens correctly; the wide strip and the HDRi RAW work; memory and speed targets (or reported misses); a cyanoneg-ready export went through cyanoneg without Photoshop. On acceptance, merge `stage-1-foundation` to `main` and write the stage 2 plan.

---

## Coverage of the design (stage 1 row of section 15)

| Design item | Task |
|---|---|
| Workspace, CI on Mac + Windows | 1 |
| TIFF reader, full matrix, IR page kept, `ImageSource`-ready boundary | 2, 3, 4, 6 |
| Colour management in, display, out; assumed-profile notices | 5, 7, 9, 13 |
| Tiled viewer with pyramid, zoom/pan, >16,384 px images | 6, 9, 13 |
| Film setup | 7, 14 |
| Edit document, undo | 7, 8, 14 |
| Sidecar with versions, autosave, backup, orphan re-link, read-only fallback | 12, 14 |
| Thumbnail strip, next/previous | 15 |
| 90° rotation | 7, 9, 14 |
| Export TIFF/JPEG, resize, metadata with filename pre-fill, presets incl. "For cyanoneg" | 10, 11, 16 |
| Memory and speed targets on the laptop | 9, 13, 17 |
| Never modify the original | 11, 17 |

Not in stage 1 by design: tone tools, negative conversion (raw negatives display as scanned), healing (the sidecar reserves `heals/`), crop/straighten/flip, sharpening, printing, settings presets.

The `ImageSource` trait from design 6.1 is not introduced yet: with one reader it would be an abstraction with a single implementation. `pe-engine` touches the reader only inside `scan.rs` and `peek_meta`, which is where the trait goes when a second reader (camera RAW) arrives.
