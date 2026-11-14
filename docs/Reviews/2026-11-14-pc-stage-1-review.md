# Stage 1 review from the PC (14 November 2026)

The Windows PC's review of stage 1 against the design's "done when" (design section 15, stage 1; plan Task 17 step 8). It was written for comparison with the Mac's own stage 1 review, so it keeps apart **what was seen on the PC** and **what comes from the Mac's record**. Branch `stage-1-foundation`, reviewed at `d3ae042`; the measurements were made at `592c807`, and repeated at `269fd9e` for everything the export speed-up touches. Every figure here is in the results file (`docs/superpowers/plans/2026-11-11-stage-1-results.md`), in the section named.

**Verdict from the PC: stage 1 meets its "done when" on Windows.** Nothing seen on the PC stands in the way of accepting it. The carried-forward items below are known and scheduled, and none of them is part of stage 1's conditions.

> **Correction after comparing with the Mac's review (`2026-11-14-mac-stage-1-review.md`), 14 November: the Mac is right.** The round 5 response promised that IH-7 to IH-13 and IH-15 would each be "fixed or will get a recorded decision before stage 1 is signed off" (`2026-11-13-response-to-round-5-review.md`, its list of small items and its "Next" list). This review listed them as carried forward with no date (section 4, item 2), which does not keep that promise. IH-9 is fixed (`380558b`); the other six are open. Two were re-checked on the PC: `SourceStamp` still derives `PartialEq` (IH-11), and `a_finished_rebuild_does_not_postpone_the_autosave` still sleeps 300 ms (IH-8). They come **before** sign-off. Ste has agreed; the fixes are being made on the Mac, and IH-10 and IH-13 are Ste's decisions. Everything else in this review stands: the two reviews agree on every measurement and check.

> **Checked on the PC after the fixes (14 November, at `d368b13`; code as of `2306d00`):** IH-7, IH-8, IH-11, IH-12 and IH-15 fixed with tests on the Mac (`2e1066c` to `221bc96`); IH-10 decided by Ste (the notice now says the other edits files will be set aside) and IH-13 recorded as a known limit (`2306d00`). On the PC: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo deny check licenses` pass; `cargo test --workspace`: **483 passed, 0 failed, 2 ignored**, as expected (the Mac's 485 less its two Mac-only tests). In release, `golden`: all three match with a largest difference of **0**; `samples`: **21 of 21 pass**, "all are byte for byte as they were". The round 5 promise is kept. **From the PC, stage 1 is ready for Ste's sign-off.**

> **R5-M3 and IH-14, checked on the PC (14 November, at `127dba0`; code as of `dbe5dc0`, decision 33):** fmt, clippy and licences pass; `cargo test --workspace`: **494 passed, 0 failed, 2 ignored**, as expected (the Mac's 496 less its two Mac-only tests). `cargo test -p pe-sidecar --test review_round5 --test list_limits -- --nocapture`: both pass. The review's own test: a 30,377,980-byte container with too many entries is refused with a largest allocation of **65,557 bytes** before the refusal. The list limits: `profiles` (7,500,033-byte `edit.json`) and `supersedes` (7,500,035 bytes) are refused with a largest allocation of **8 MiB**, and `versions` (8,400,033 bytes) with **16 MiB**. In release, `golden`: largest difference **0**; `samples`: **21 of 21 pass**, byte for byte unchanged. Item 1 of the carried-forward list (section 4) is closed.

> **Round 6 fixes (R6-B1, R6-M1, R6-M2), checked on the PC (14 November, at `d364d81`, decision 34):** fmt, clippy and licences pass; `cargo test --workspace`: **505 passed, 0 failed, 2 ignored**, as expected. The Windows-only `the_held_scan_cannot_be_renamed_onto_the_destination_during_export` passes on its first run. The review's `review_round6` tests: all 3 pass. In release: golden largest difference **0**; **21 of 21** samples pass. R6-M2, the drag checks with the corrected readout (synthetic 120 file at 100%): **60 to 61 frames a second, longest gap 18 to 42 ms**; while it exports, **61 to 62, longest gap 26 to 64 ms**; no stall near a second (results file, Task 17 → Windows). The smoothness figures in section 2 now also rule out a stall of a second or more.

> **R6-B1 at the commit step, checked on the PC (14 November, at `ca8608d`; code as of `a2a770f`, decision 35):** fmt, clippy and licences pass; this is the first build of the Windows half of `install.rs` (`MoveFileExW` without replace). `cargo test --workspace`: **515 passed, 0 failed, 3 ignored**, as expected. `review_round6_signoff --locked`: passes; the commit after the original arrived returns `DestinationChanged` and the original is kept. `review_round6`: 3 pass; `install` unit tests: 4 pass. In release: golden largest difference **0**; **21 of 21** samples pass. The optional FAT/exFAT stick run was not made: no stick on the PC.

> **R6-B1 cleanup, checked on the PC (14 November, at `170d2ad`; code as of `2af846f`, decision 36):** fmt, clippy and licences pass; `cargo test --workspace`: **516 passed, 0 failed, 4 ignored**, as expected. `review_round6_signoff --locked`: passes (`DestinationChanged`, the original kept); `review_round6`: 3 pass. In release: golden largest difference **0**; **21 of 21** samples pass.

## 1. The design's four conditions

| Condition (design section 15) | Seen on the PC | From the Mac's record |
|---|---|---|
| Every sample opens correctly on both machines | `samples.rs` in release: **21 of 21 pass**, before and after the export speed-up. Each opens with the expected structure, scan type and notice, draws a display tile and exports a 512 px 16-bit TIFF that reads back. Every file is hashed before and after: "byte for byte as they were" (Task 17 → Windows) | 21 of 21 pass (Task 17, "Every sample") |
| ...including the 23,651 px strip and the HDRi RAW, shown as the raw negative it is | Strip: 23651×3021 grey, 7 levels, AssumedGrayGamma22, export 512×65. Opened, fitted, zoomed and panned end to end by hand with no blank or stale tiles (Task 13b). HDRi RAW: RawNegative with the "not converted" notice (`samples.rs`), and the raw-negative badge in the window (Task 13c) | The same scan types and notices (Task 17) |
| Memory and speed targets met **on the laptop** | All met: see section 2 | (Mac figures are not the measure) |
| A cyanoneg-ready export goes through cyanoneg without Photoshop | `Lots.tif` exported in the app with *For cyanoneg*: 2835×1882, 16-bit, uncompressed, sRGB, 360 ppi. Then `python -m cyanoneg.pipeline <export> --profile linear`: "1 of 1 negatives written", no colour-space error, negative 2835×1882 16-bit. **Pass** (Task 17 → Windows, step 5) | (no record on the Mac) |

## 2. Speed and memory on the laptop

Laptop: AMD Ryzen 5 5500U, 8 GB, AMD Radeon integrated graphics (Vulkan), 1920×1080 at 150%, Windows 11 Home. Release builds.

| Target (design section 13) | Result |
|---|---|
| Open a 35mm 8-bit scan to sharp, under 2 s | `Lots.tif` **0.33 s** (in-app `--debug` readout) |
| Open a 120 HDRi RAW to sharp, under 6 s | synthetic 5400×6800 file (318 MB) **1.02 s** on the first opening after start-up |
| Export a 120 frame as 16-bit TIFF, under 30 s | `BAD.tif` **4.8 s** after the speed-up (`575686d`), 10.5 s before it. All five benchmark exports are **byte-identical** before and after |
| Peak memory with a 120 HDRi RAW open, under 2.5 GB | worst seen **about 1.2 GB** (948 MB working set + 288 MB GPU), while switching photos quickly during an export. 1.1 GB with the synthetic file at 100% after panning across it |
| Smooth pan and zoom | **60 to 63 frames a second** at 100% on the synthetic file, longest gap 18 to 29 ms, and **61** while it exports |
| Rapid switching (B6): memory settles | 5 s after letting go: 389 to 395 MB, against 388 to 395 MB for the same photo opened on its own |
| First save and close straight after an edit, report if over 3 s | first save 0.66 s (`Lots.tif`) and 0.83 s (synthetic); close 0.22 s and 0.31 s, the edit saved both times |
| Closing mid-save (B1) | ten turn-and-close tries within one second each, **10 of 10** with the right turn count. **Done in an ordinary folder:** the OneDrive version is skipped for now at Ste's choice, because OneDrive is not running on the PC |

## 3. The rest of stage 1, as checked on the PC

| Area | What the PC checked | Result |
|---|---|---|
| Display pass-through (Task 1b) | screen readback of 17 greys, R/G/B patches and a 512-step ramp | 62,080 pixels, **0 differ**, with no configuration |
| Colour round trip (Task 5) | near-black table | identical to the Mac row for row |
| Golden renders (Task 17 step 0) | three committed 16-bit TIFFs | largest difference **0**: Windows and macOS render alike |
| Viewer (Task 13b) | sharpness, seams, the strip, opening, zoom and pan controls | all pass (Ste at the screen) |
| Screen profile and notices (Task 13c) | badges; `EDITED.tif` against Photoshop at 100% | every pixel within 1 step, 45.5% identical |
| Editing controls (Task 14) | six steps | all pass; the three items found (fit margin, folder-memory spelling, fit after switching) were fixed on the Mac. The two fit fixes were re-checked here (Task 15 step 5); the folder-memory fix rests on its tests |
| Thumbnail strip (Task 15) | five steps | all pass |
| Export (Task 16) | six steps, all three presets | all pass |
| Tests and gates | `cargo test --workspace` at `269fd9e`; fmt, clippy, licences | **479 passed, 0 failed, 2 ignored**; all gates pass |

## 4. Carried forward (known, scheduled, not stage 1 conditions)

1. **R5-M3 with IH-14:** an edits file from elsewhere can cost memory before its limits are checked. To fix before edits files from other people are opened (round 5 response). ~~Not fixed yet.~~ **Fixed on the Mac (decision 33) and checked on the PC** (see the top).
2. **Low review items IH-7, IH-8, IH-10 to IH-13 and IH-15:** ~~to fix where cheap, or with a written decision~~. **Corrected:** these come before sign-off, as the round 5 response promised (see the correction at the top). **Now all fixed or decided and checked on the PC** (see the top). IH-14 goes with R5-M3.
3. **The OneDrive turn-and-close check:** skipped for now at Ste's choice.
4. **The thumbnail cache is never trimmed** (about 20 KB per save).
5. **The top bar wraps onto two or three rows** with a long file name or a notice showing, which moves *Export…* (seen in Tasks 16 and 17).
6. **Smoothness has not been judged by eye** by Ste on the PC. The figures above are from the readout.
7. **CI:** the Windows half of "green on both" is the tests run on the PC; GitHub refused the manual CI runs for the spending limit.

Answered since the checks: `tiles_skipped` staying at 0 during switching is what this design gives (the Mac's reading of the code, `d3ae042`). The plan's expectation was changed, not the app.

## 5. Where the PC and the Mac might differ

For the comparison with the Mac's review, these are the places where the PC's view rests on something other than its own run:

- **The Mac's half** (21 samples on the Mac, its golden match, its side-by-side check against Preview) is taken from the results file, not seen here.
- **"Checking this scan…"** took under 0.6 s, but the file was in the system's memory cache. A cold read would add the disk's time.
- **Loads in the speed tool** were from the memory cache (Task 6b has cold figures: `BAD.tif` 2.0 s).
- **Several stage 1 hand checks were made by Billy driving the app**, not by Ste: Tasks 14 (steps 4 to 6), 15, 16 and 17.

## 6. Recommendation from the PC

Accept stage 1 on the Windows side **once the six round 5 items are fixed or decided** (corrected after comparing with the Mac's review; this now matches the Mac's recommendation). **They are, and the PC's checks pass on the fixed code:** stage 1 is ready for Ste's sign-off. Merging `stage-1-foundation` into `main` and writing the stage 2 plan follow, with Ste's say-so.
