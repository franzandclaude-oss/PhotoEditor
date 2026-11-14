# Stage 1 review from the Mac (14 November 2026)

The Mac's review of stage 1 against the design (section 15, stage 1; plan Task 17 step 8), to be set beside the PC's (`2026-11-14-pc-stage-1-review.md`). Branch `stage-1-foundation`, reviewed at `6680c2a`. The code has not changed since `269fd9e`, where the PC made its measurements and ran its tests (`git diff 269fd9e..HEAD -- crates Cargo.lock Cargo.toml` is empty), so the PC's figures apply to this commit unchanged.

**Verdict from the Mac: the design's "done when" is met on both machines. One thing stands before acceptance: a promise made in writing in the round 5 response has not been kept.** It does not touch anything that was measured or checked. It is the one place where this review differs from the PC's (section 2).

## 1. The design's "done when"

The design's stage 1 row has one "done when" cell. The PC's review splits its first clause in two and so counts four conditions; the content is the same.

| Condition | Evidence | Met |
|---|---|---|
| Every sample opens correctly on both machines | `samples.rs` in release: 21 of 21 pass on the Mac, run again today at `d3ae042`, and 21 of 21 on the PC at `269fd9e`. Each opens with the expected structure, scan type and notice, draws a display tile, exports a 512 px 16-bit TIFF that reads back, and is byte for byte unchanged afterwards | Yes |
| ...including the 23,651 px strip and the HDRi RAW, shown as the raw negative it is | Strip: grey, Gray Gamma 2.2 notice, panned end to end by hand on the PC (Task 13b). HDRi RAW: `RawNegative` with the "not converted" notice on both machines, and the raw-negative badge in the window (Task 13c) | Yes |
| Memory and speed targets met on the laptop | Section 3 | Yes |
| A cyanoneg-ready export goes through cyanoneg without Photoshop | On the PC: *For cyanoneg* export of `Lots.tif`, then `python -m cyanoneg.pipeline … --profile linear`: one negative written, same size, no colour error (Task 17 → Windows, step 5) | Yes |

Also run on the Mac today at `d3ae042`: the four gates (fmt, clippy, `cargo test --workspace`: **481 passed, 0 failed, 2 ignored**, licences), and the golden renders (largest difference 0).

## 2. The difference from the PC's review

The round 5 response (`docs/Reviews/2026-11-13-response-to-round-5-review.md`) says of the in-house findings IH-7 to IH-15: "each will be fixed or will get a recorded decision before stage 1 is signed off". Its "Next" list repeats it: "Before stage 1 sign-off: IH-7 to IH-13 and IH-15, fixed or decided". IH-14 goes with R5-M3, before edits files from elsewhere, and is not part of this promise.

IH-9 was fixed (`380558b`). The other six are still open; each was checked in the code today:

| Item | What it is | Still open because | Needs |
|---|---|---|---|
| IH-7 | *Discard* while a *Try again* that carries held changes is loading has no effect; the changes come back | `Session::discard` has no case for that reload | A fix (refuse with `Refusal::Frozen`, as for any frozen photo) |
| IH-8 | `a_finished_rebuild_does_not_postpone_the_autosave` relies on a 300 ms sleep | the sleep is still there (`pe-app/tests/persistence.rs`) | A fix (wait on a checkpoint) |
| IH-10 | The first save beside the scan sets other edits files in the app's folder aside as `.replaced`, though the notice said they were left alone | `disk_writer.rs` unchanged | **Ste's decision:** leave them in place, or change the notice's wording |
| IH-11 | `SourceStamp` treats an unreported modified time or file id as "the same" | it still derives `PartialEq` (`pe-engine/src/source.rs`) | A fix (unreported never counts as the same) |
| IH-12 | A scan rewritten larger during a load says "not enough memory" instead of "this file changed" | `load_scan` still refuses the grant before checking the stamp | A fix |
| IH-13 | A 64-bit hash of the profile is the only identity for cached transforms; a deliberately made collision would mis-draw the user's own photo | unchanged (`pe-color/src/profiles.rs`) | **Ste's decision:** record as a known limit, or key the caches by the SHA-256 already computed |
| IH-15 | Test gaps: two tolerances on wrong premises (`quick_preview_is_small_rgba` allows grey channels one step apart; `table_path_keeps_flat_areas` says "a few" steps but allows far more); the near-black limits held only by an ignored test | unchanged | A fix for the tolerances; a recorded decision for the near-black test (proposed: stays ignored, run by hand at each stage review, since CI is now manual) |

The PC's review lists these as carried forward ("to fix where cheap, or with a written decision"), with no date. That is the difference: by our own written word, they come before sign-off, not after. None of them changes a pixel, a measurement or a hand check above.

**Done, 14 November, after this review (option A, Ste's choice):** IH-7, IH-8, IH-11, IH-12 and IH-15 fixed, each with a test that failed first or was shown to catch the fault (`2e1066c` to `221bc96`). The near-black test is decided as run by hand at each stage review; it was run on the Mac and matched the Task 5 table exactly. Ste decided IH-10 (the notice now says the other edits will be set aside, `2306d00`) and IH-13 (a known limit, recorded on `IccProfile::hash`). The round 5 response has a status table. Gates on the Mac at `2306d00`: 485 passed, 0 failed, 2 ignored; golden renders and the 21 samples pass in release. These are code changes, so the PC should run the gates, golden and samples once more.

## 3. Speed and memory on the laptop (design section 13)

From the PC's run (results file, Task 17 → Windows). Targets that belong to later stages are listed so none is quietly dropped.

| Target | Laptop | Met |
|---|---|---|
| Open a 35mm 8-bit scan to sharp, under 2 s | 0.33 s | Yes |
| Open a 120 HDRi RAW to sharp, under 6 s | 1.02 s (synthetic 318 MB file) | Yes |
| Pan and zoom, at least 30 frames a second | 60 to 63; 61 during an export | Yes |
| Export a 120 frame as 16-bit TIFF, under 30 s | 4.8 s (10.5 s before the speed-up) | Yes |
| Peak memory with a 120 HDRi RAW open, under 2.5 GB | about 1.2 GB at worst, GPU included | Yes |
| Tone slider, at least 15 updates a second | no tone tools yet | Stage 2 |
| Spot heal, under 0.3 s | no healing yet | Stage 4 |
| Find dust on a 35mm frame, under 10 s | no dust finding yet | Stage 5 |

## 4. The stage's contents, line by line (design section 15)

| Content | Where | Proof |
|---|---|---|
| Workspace | six crates (`pe-app`, `pe-engine`, `pe-color`, `pe-io`, `pe-sidecar`, `pe-testkit`) | Task 1; the four gates on both machines |
| CI on Mac and Windows | `.github/workflows/ci.yml` | **Departure,** section 5 |
| TIFF reader, full matrix, infrared page kept | `pe-io/src/tiff_read/` | Tasks 3 and 4 (generated fixtures for every row of design 6.1, independently reviewed); `infrared_needs_sixteen_bit_gray_of_the_same_size`; the 21 samples |
| Colour management in, display, out | `pe-color`; the display profile in `pe-app` | Task 5 (independently reviewed, nothing found); Task 1b pass-through exact on both (0 of 62,080 pixels differ on the PC); `EDITED.tif` against Photoshop within one step on the PC; Ste's side-by-side against Preview on the Mac today (colours match, crisp at 100%); golden renders identical on both |
| Tiled viewer with pyramid, zoom and pan | `pe-engine` renderer, `pe-app/src/view/` | Task 13b, by hand on the PC (Ste at the screen): sharp, no seams, the strip panned end to end |
| Film setup | `classify`, the film panel | Task 14; scan types and notices for all 21 samples |
| Edit document, undo | `pe-engine/src/doc.rs`, `history.rs` | Tasks 7, 8 and 14 |
| Sidecar with versions | `pe-sidecar` (format 2) | Task 12 (independently reviewed); `versions` and the format 2 tests; Task 14 by hand on the PC |
| Thumbnail strip | `pe-app/src/strip/` | Task 15, five steps by hand on the PC |
| 90° rotation | `Geometry::quarter_turns` | Task 14; `export_respects_rotation`; the golden file turned clockwise |
| Export TIFF/JPEG with metadata and presets including "For cyanoneg" | `pe-engine/src/export.rs`, `pe-io` writers, the export window | Tasks 10, 11 and 16 (six steps by hand on the PC); cyanoneg, section 1 |

## 5. Departures from the design, stated

- **CI is manual and Windows-only** (design 12.1 asks for macOS and Windows on every push). Changed 14 November with Ste, to stay inside GitHub's free minutes. The last green CI run is `43596309664` (`711c0b4`, 14 November). The two manual runs since were refused by GitHub before starting (spending limit). In their place: the four gates on the Mac before every commit, and on the PC at `269fd9e` (479 passed, 0 failed).
- **The OneDrive turn-and-close check** was skipped at Ste's choice (OneDrive is not running on the PC). The ten tries passed in an ordinary folder.
- **The plan's `tiles_skipped` expectation was wrong** and has been corrected (`d3ae042`); the app is unchanged.

## 6. The user's eye (design 12.1, layer 6)

- **Mac:** Ste compared the app with Preview side by side today: the colours match, and it is crisp at 100%.
- **PC:** Ste was at the screen for the viewer check (Task 13b), the notice badges (Task 13c) and Task 14 steps 1 to 3. Task 14 steps 4 to 6, and Tasks 15, 16 and 17, were driven by Billy. Smoothness on the PC is measured (60 frames a second) but has not been judged by Ste's eye. If Ste wants to, two minutes dragging the big file on the PC closes that.

## 7. Carried forward (agreed with the PC's list)

1. ~~R5-M3 with IH-14~~: fixed 14 November before the acceptance review (`68b372d`, `dbe5dc0`; handover decision 33). Mac at `dbe5dc0`: 496 passed.
2. The thumbnail cache is never trimmed (about 20 KB per save).
3. The top bar wraps onto two or three rows with a long file name or a notice, which moves *Export…* (seen on the PC).
4. Tests not written: `quick_preview_reads_little` (needs a counting reader), and the Windows half of `scan_swapped_in_before_rename_is_refused`.
5. The OneDrive check (section 5).
6. Tasks 5 and 6 have had the in-house read but not an independent one; the next independent review should cover them.

## 8. Recommendation from the Mac

Before accepting stage 1, keep the round 5 promise:

1. Billy fixes IH-7, IH-8, IH-11, IH-12 and the two tolerances in IH-15, each with a test that fails first. This is a few hours' work.
2. Ste decides IH-10 and IH-13, and the near-black test in IH-15 is recorded as run by hand at each stage review.

Then Ste accepts stage 1. Merging `stage-1-foundation` into `main` and writing the stage 2 plan follow, with Ste's say-so.

The other way, if Ste prefers: record all six as moved to stage 2, with that decision written into the round 5 response, and accept today. That is a change to what the reviewer was told, so it should be said there, not left implied.
