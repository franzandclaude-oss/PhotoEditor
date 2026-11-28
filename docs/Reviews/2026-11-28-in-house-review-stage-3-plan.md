# In-house review of the stage 3 plan

**Date:** 28 November 2026
**Plan reviewed:** `docs/superpowers/plans/2026-11-28-stage-3-negative-conversion.md` as first written (`eb838da`, branch `stage-3-negative-conversion`). The same version went to the independent review the same day.
**How:** three read-only reviewers, each checking its findings against the code at `eb838da`:
- **A:** the engine and the conversion maths (Tasks 2, 4–8, 15);
- **B:** the app (Tasks 1, 3, 9–14, 16);
- **C:** safety, file formats, tests and coverage across the whole plan.

Billy spot-checked the gravest claims in the code before accepting them: the develop lock and the tile pool (A1), the unclamped resize and tone stage (A3), `revision` rising on non-edits (B2), the preset format check (C3), and the tone reset in `read_older` (C5).

**Outcome:** every finding below is accepted. **The plan is not revised yet**: the revision waits for the independent review, so both sets of findings go in together and the outside reviewer's line references stay valid. Where two reviewers found the same thing, the IDs are joined.

## The findings that would have broken things

| ID | Severity | What was wrong | What the plan will do |
|---|---|---|---|
| A1 | Must fix | The conversion tables are built **in parallel while holding the develop lock**. A tile thread waiting on that parallel build picks up another tile job from its own pool (`worker.rs:750-756`), which asks for the same lock on the same thread: **the app freezes**. Tone is safe today only because `ToneStage::new` uses no rayon | Build the tables on one thread, or outside the lock with a checked insert; never run rayon while holding a renderer lock. A test drawing many tiles on a small pool during a conversion drag (Tasks 4, 5) |
| A2 | Must fix | `Develop` offers only `apply` and `trace`, but the histogram needs the values before Levels and the Curves input. With the cached tiles now scanner values, **the Levels and Curves graphs would count the orange negative** | `Develop::convert` and `apply_with_curves_input`; `count_histograms` converts first. A test that `levels_input` on a converted negative is the histogram of the converted, balanced values (Task 5) |
| A3 | Must fix | Above white the positive keeps rising to `T_MAX = 4`: **about 1,000× white for a dust speck or the holder's opaque edge, at contrast 0**. Nothing clamps without Levels or Curves, and the export resize never clamps (`resize.rs:5-6`), so **every speck becomes a white block with dark rings in a resized JPEG** and in the stored preview, while the screen looks fine | Bound the positive: a soft shoulder above white and a floor below black, so values stay within a few times `2^exposure`. Tests: every table entry within the bound for every test conversion; a resized export of a frame with one opaque pixel shows no block or ring (Task 4) |
| B1 | Must fix | Auto's trim cuts the film border off the screen, and samples are kept inside the trim, so **the film-base eyedropper can never reach the border** — the very fix the "base estimated" notice tells you to make | While the base eyedropper is armed, the view shows the untrimmed scan (the trim tool's mechanism); the eyedropper is off while Auto is still working. Test: with Auto's trim set, a click on the border is accepted (Task 11) |
| B2, A9 | Must fix | `Job::Auto` is matched on photo, version and `revision`, but `revision` rises on non-edits (version switch, add, rename, delete, export details, the whole-file check finishing: `photo_state.rs:719-830`) and restarts on every opening. **An untouched photo could get Auto as an undo step, or a stale answer could land after switching away and back** | `Job::Auto` carries `opening` and the `Arc<EditDoc>` asked for, as samples and histograms do (`session.rs:1437-1441`); dropped on any mismatch and while frozen. The late-answer test switches back before releasing the answer (Task 8) |
| B3 | Must fix | `History` cannot replace its starting step, and the plan names no way to. **Undo, Discard, Start again, or a second version could leave a photo stuck on the negative** with Auto never running again; a preset or Copy applied before Auto lands is overwritten; applying mid-drag splits the drag | **Edits are refused while Auto is pending** (the picture is already hidden by C9). Auto is always applied as the starting point through one named `PhotoState` method. Rules stated for each version, Discard, Start again and Auto failing. Tests for each (Task 8) |
| B4 | Must fix | "Copy from previous photo" holds only tone (`session/presets.rs:21-48`), and a photo counts as edited only on a tone change, so **a roll where you only touched the conversion can't be copied at all** | `PreviousPhoto` carries the conversion and scan type; conversion edits by you (not Auto) mark the photo edited; offered raw negative to raw negative with matching channels (Task 13) |
| C1 | Must fix | After *Keep edits* on a rescanned photo of a different size, **a trim from the old scan can lie outside the new one**: either every save is refused or the renderer gets an empty rectangle | On any fingerprint change, every version's trim is made valid for the new size, or dropped; `Placed` never panics on a bad trim. Two tests (Tasks 6, 8) |
| C2 | Must fix | `apply_edit` makes only tone valid (`photo_state.rs:683`); the folder memory is read unchecked (`folder_memory.rs:42-52`) and feeds Auto. **A damaged memory file would give a document every autosave refuses** | `apply_edit` runs `Conversion::make_valid` and the trim's; folder memory checked when read; Auto's result goes through `make_valid`. Tests (Tasks 2, 8) |
| C3, B7 | Must fix | The preset reader refuses any format other than the current one (`settings_presets.rs:415`). **Raising it to 2 would make every preset you've saved unusable** | Formats 1 and 2 both read; a format 1 fixture written by the stage 2 code; the conversion group offered only on raw negatives with matching channels; checked by `GroupValues::check` (Task 13) |
| C4 | Must fix | The "nothing else changes" hashes would be recorded **after** the new code is written, so they could not catch a change; no raw-positive case exists to compare | Record them first, at `71d216e` in a temporary worktree, on the Mac and the PC, before any rendering change; include histogram counts and the stored preview (Task 5, PC step) |

## Should fix

| ID | Finding | Change |
|---|---|---|
| C5, A13 | `read_older` resets tone for every older version after its `match` (`migrate.rs:44-46`): **a `3 =>` arm would wipe the tone of every format 3 file**. The handover's "frozen shapes" rule for format 4 isn't mentioned | Tone reset limited to formats 1–2; formats 1–3 reset the new fields to defaults; the frozen-shapes rule followed, or a decision recorded; the pinned `FORMAT_VERSION` tests updated (Task 2) |
| C7 | Saving Auto's result is unspecified: either every raw negative merely looked at gets an edits file, or Auto runs again on every open (breaking "Auto sets numbers once") | **Question 2 for Ste**; then stated and tested (Task 8) |
| A4, C12 | An embedded profile on a raw negative, or a developed scan marked "raw negative", makes the pyramid average in the wrong light, and a bad profile fails every tile | Raw negatives ignore the input profile: identity linearizer always; the profile picker hidden for them; `tests/doc.rs` table updated (Tasks 5, 10) |
| A5 | `render_preview` is a free function with no renderer and builds `ToneStage` directly | `Develop::new` buildable without a renderer; `render_preview` takes one; its source gives scanner values for raw negatives (Task 5) |
| A6 | Rounding the trim outward at reduced levels keeps a border-and-picture pixel: **a dark line at fit view and in the preview**, and the histogram's "no red once trimmed" test fails | Round inward at reduced levels, at least 1 pixel; test a trim off the 2ⁿ grid; say which level each trim test runs at (Task 6) |
| A7 | 8-bit dither is keyed on output position, so a trimmed and an untrimmed export can't match byte for byte | Compare as 16-bit TIFF at original size (Task 6) |
| A8, B10, C11 | Task 1's Levels-input cache is keyed too narrowly (no turn; later no conversion or trim), and the engine has no drag-end signal | Key on everything before Levels; one key kept, dropped when it changes; a test that a turn or Auto mid-drag redraws correctly (Tasks 1, 5) |
| A10 | Auto's border finder: an open (bare-light) holder, sprocket holes, no border but an opaque holder, and float sums that aren't repeatable | Generated negatives with open holders and sprocket holes; holder trimmed even without a border; sums in a fixed order; a same-bits-twice test (Task 7) |
| A11 | Two Task 4 tests check the wrong thing: "1 ulp after the matrix" will fail; "bit for bit before" can't catch a maths error | A proper error bound after the matrix; hand-worked values for the maths (Task 4) |
| A12 | Contrast pivots at white, so it mostly moves the mid-tones (~4.6 stops across ±50) and Auto lands mid-tones dark | **Question 4 for Ste**; recommended: pivot at mid-grey (Task 4, C3) |
| B5 | Before/after never redraws after a conversion change; fixing that makes split view slow conversion drags | `conversion` added to `BeforeCache`'s comparison; the before side holds still during a conversion drag (Task 14) |
| B6 | The trim tool's whole-scan view: rebuilt each frame it never goes sharp; not ended by Undo, version changes, Discard or Reload; split view misaligned; panning and Enter in a text field unstated | Built once and kept; ended by everything that ends image tools today (`session.rs:1110-1124`); split view closed and `\` ignored while trimming; rules for panning and Enter (Task 12) |
| B8 | Folder memory unchecked and written ~60 times a second during a conversion drag; holds no film kind or channel count | Checked on read; written on drag end or a commit; film kind and channel count stored (Task 8) |
| B9 | The open-to-sharp timer would stop before Auto lands; the bench drives the worker, not the session | Sharp counts only once the conversion is set; `--open-raw` follows the session's order; the in-app drag figure is Task 17's (Tasks 9, 16) |
| B11 | Notices are one profile notice at a time, as fixed text; a souped raw scan needs two, and "base estimated" vanishes on reopen | Session-owned badges, like the souped one; whether "estimated" is saved stated (Task 8) |
| B12, C9 | Test windows are 40 × 30 (below the 64 px trim minimum); `Trim::make_valid` can't say "no trim possible"; presets and Copy can't carry film ticks | `make_valid` gives `Option<Trim>`, `None` under 64 px; a ≥128 px raw-negative fixture; the impossible preset/Copy cases dropped from `special_film_never_auto_converts_on_open` (Tasks 2, 8, 10, 12) |
| B13 | Changing the scan type in Film Setup isn't covered (to raw negative: does Auto run? from raw negative: the trim stays) | Rules stated and tested both ways (Tasks 6, 8) |
| B14 | *Detect* and the base eyedropper's 50th-percentile check need worker jobs the plan doesn't name | Named worker jobs with the late-reply and undo rules; the percentile comes with Auto's reply (Tasks 11, 12) |
| C6 | The format 3 fixture would open as "fingerprint differs" and is below 64 px | Written against `pe_testkit::hdri_raw` at ≥128 px with its real fingerprint (Task 2) |
| C8, A16 | Timing assertions inside `cargo test` (debug, Windows CI) will flake; a "120-sized" test at 8,000 × 10,000 is twice the design size; one trim test compares every pixel of 500 sizes × 4 turns × every level | Timings `#[ignore]`d and run by hand, as the repo already does; design-sized 120 fixture; sampled pixels (Tasks 4, 6, 7) |
| C10 | `samples.rs` catch-all rows for `35mm-bw`, `120-bw` and `souped-*` would fail on the new RAW scans | Named rows ahead of the catch-alls (Tasks 15, 16) |
| C13 | Format 4 saves open read-only on `main` and the PC until the PC is on this branch | Handover note and PC step: use copies, or keep both machines on the branch |
| C14, A14 | A derived `Default` gives `on: false`, base 0 (invalid); `make_valid` must leave alone everything `validate` accepts | Hand-written `Default`; one shared tolerance rule; a tolerance-edge test; `doc_json_shape_is_pinned` listed (Task 2) |

## Minor

| ID | Finding | Change |
|---|---|---|
| A15 | "Times 65,535 is a whole number" is false in floating point | Test by bits against `k / 65535` |
| A17 | Making `Geometry`'s methods private breaks integration tests and 21 literals; 6 production `source_of` calls, not 9; the level origin offset is needed by the viewer | Listed in Task 6; `Placed` exposes the offset; `click_on_image` goes through it |
| A18 | A conversion drag re-runs all of tone; 30/s on the Mac with tone set is unlikely; each step does 196,608 f64 logs | Expect to report the number; precompute `log10(k/65535)` so the table still equals the reference |
| A19 | Which average an eyedropper traces (negative vs converted) | Base eyedropper averages scanner values; tone eyedroppers average converted values; `DevelopTrace` carries both |
| B15 | Cmd+Shift+N would be refused on a black-and-white raw negative; no shortcut clash | Offered on any raw negative only; tested |
| B16 | `a_conversion_change_redraws_the_histogram` can't fail | Assert the Levels and Curves graphs stop being current |
| B17 | Eyedropper types and `handle_sample` need naming for the conversion | Named in Task 11 |
| C-M1 | JSON can't hold NaN, so the NaN file tests pass for the wrong reason | NaN tested on `validate()`; `1e39` in the files |
| C-M2 | The "older build refuses format 2 presets" test can't run on this branch | A worktree check at `71d216e`, recorded |
| C-M3 | `GOLDEN_FILES` is a fixed list of five; the conversion constants become part of saved edits | Task 17 adds the names; a note that changing the constants later needs a format bump |
| C-M4 | `same_levels_input` gets the conversion and trim only in Task 10, but they change pixels from Task 5 | Moved to Tasks 5–6 |
| C-M5 | There is no 120 HDRi RAW sample; the 6 s target is set for 120 | **Question 5 for Ste** (a 120 RAW scan) |
| C-M6–M9 | No `tests/data` README; no `rand` crate; Auto's statistics must stream by tile; the raw sample's TIFF matches the plan's assumptions (checked) | Wording fixed |

## Questions for Ste

1. **Your raw sample's old edits.** Its edits file has a curve set while it showed as a negative. Keep that curve on top of the new positive, reset it, or ask on open? *Recommended: reset tone on raw negatives saved before stage 3 — it was set for the wrong picture.*
2. **Does just looking at a raw negative create an edits file?** Auto's result has to be saved, or it runs again on every open and may give different numbers. *Recommended: yes, saved (hidden, as all edits files are).*
3. **Presets saved by the new build without a conversion** written in the old format, so the PC's stage 2 build can still read them? *Recommended: yes.*
4. **Contrast.** As planned it pivots at white, so it mostly brightens or darkens the mid-tones. *Recommended: pivot at mid-grey, so contrast spreads the tones apart without moving the middle.*
5. **A 120 HDRi RAW scan** for the speed target (the only raw sample is 35 mm).

Also changed in the plan's calls: **C10** — while Auto works (under a second), edits wait (B3).
