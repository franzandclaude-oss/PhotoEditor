# Stage 2 review from the PC (25 November 2026)

The Windows PC's review of stage 2 against the design (section 15, row 2; plan Task 20 step 6; On the PC step 27), to be set beside the Mac's (`2026-11-25-mac-stage-2-review.md`). As for stage 1, it keeps apart **what was seen on the PC** and **what comes from the Mac's record**. Branch `stage-2-tone-colour`, reviewed and run at `cb3c920`, which holds the Mac review's fixes (decisions 105 corrected, 167 to 171). The independent review runs at the same time (brief `2026-11-25-stage-2-acceptance-review-brief.md`). Every figure here is in the results file (`docs/superpowers/plans/2026-11-14-stage-2-results.md`), in the section named.

**Verdict from the PC: stage 2 meets its "done when" on Windows.** The PC agrees with the Mac's review on every point it could check, and its own runs pass on the fixed code. One test failed once in the first full run and could not be made to fail again (section 5, item 1); it is recorded, not hidden, and does not stand in the way. Before the merge, the Mac review's P1 (Ste's open-to-export run on the PC, or a written note) and P3 (the stage 1 spare review) still need settling.

## 1. The design's "done when"

| Condition (design 15, row 2) | Seen on the PC | From the Mac's record |
|---|---|---|
| An 8-bit scan, open to exported final | At `cb3c920`: **1010 passed, 0 failed, 4 ignored** (the expected figure); fmt, clippy and licences pass; in release golden **9 of 9** (the two tone files within tolerance), the **21 samples** pass, golden files unchanged. Export by hand: step 4 and Task 19's hand check, step 6 | Mac 1019/0/8 at `231a3e6`, golden and samples pass |
| ...with tone and colour (the eight tools, saved settings, before and after) | Each task's tests on Windows; Billy drove the hand checks of Tasks 13 to 19 on the PC, every step passing (handover steps 15 to 24). Ste's own PC checks: the Levels milestone (17 November, with export and reopening), the five-tool drag (decision 164), the Photoshop look (step 26) | Ste's Mac hand checks of Tasks 11 to 19, every step passed |
| ...that he is happy with | Ste's look by eye against Photoshop on the PC: passes (24 November) | Ste's acceptance, 25 November |
| ...without Photoshop | Curves against Photoshop 2026 on Windows (step 26): exactly the Mac's figures, mean 0.018 of an 8-bit step, worst 0.04 (C6 confirmed). Levels against Photoshop on Windows (17 November, at `fd357bc`): mean 0.014 of an 8-bit step, worst 0.80. Saved settings made on the Mac applied on the PC (step 22) | Decisions 103 and 165 |

The PC agrees with the Mac's reading of the third row: on the PC, Curves, black-and-white, toning, before and after and saved settings have been under Billy's hands, not Ste's (P1 below).

## 2. Plan Task 20 on Windows

- **Step 2** (the gates, golden, samples, the Windows identity hashes): done at `2f47fd4` (1001/0/4) and again now at `cb3c920` (1010/0/4). `identity_tone_leaves_every_stage_1_output_alone` runs and passes on Windows. `git diff --exit-code crates/pe-engine/tests/golden/`: no output.
- **Step 3** (speed on the laptop): done at `2f47fd4` (section 3). The code since then changes no drawing or tone path (decision 166's scroll bar and the review fixes), so the figures stand.
- **Step 4** (Photoshop): done on the PC by number and by Ste's eye (step 26).
- **Step 5** (Ste's acceptance): given on the Mac; on the PC see P1.
- **Step 6**: this review.

## 3. Speed and memory on the laptop (design section 13)

Laptop: AMD Ryzen 5 5500U (12 threads), 8 GB, AMD Radeon integrated graphics, 1920 × 1080 at 150 %, Windows 11 Home. Release builds, at `2f47fd4` (results file, "Task 20: the stage 2 checks, Windows").

| Target (design 13) | Result on the laptop | |
|---|---|---|
| Tone slider drag, fit view, ≥ 15 a second | Window, five tools on, split view on and off: **28 to 44**. Bench (1920 × 1080, larger than the window's photo area): 18.6 / 47.4 (`BAD.tif`, full / Levels alone), **13.6** / 28.4 (`Lots.tif`), 58.8 / 59.8 (the strip) | Met in the window; **missed in the bench** for `Lots.tif` full tone. Ste accepted the shortfall for stage 2, target kept (decision 164) |
| Open a 35 mm 8-bit scan to sharp < 2 s | `Lots.tif` 0.22 to 0.27 s | Met |
| Open a 120 HDRi RAW to sharp < 6 s | synthetic 5400 × 6800 file 0.33 to 0.85 s | Met |
| Pan and zoom ≥ 30 frames a second | 60 to 61, longest gap 18 to 20 ms | Met |
| Export a (toned) 120 frame < 30 s | 9.2 to 12.0 s | Met |
| Peak memory with a 120 HDRi RAW (+ histogram, split view) < 2.5 GB | 725 MB (748 MB with four scans in turn) | Met |

The window's colour-scan figures are drawn one level softer while dragging and sharpen on release (decision 65's "softer only when needed"), as the Mac's review notes. The heal and dust targets belong to later stages.

## 4. Checked again on the PC for this review (25 November, at `cb3c920`)

- **The four gates:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check licenses`: pass. `cargo test --workspace`: **1010 passed, 0 failed, 4 ignored**, exactly as worked out (1002 plus the eight Windows-running tests of decisions 167 to 171; the pipe test is Unix only). Seen in the second and third full runs (the third on the code exactly as pulled); the first is section 5, item 1.
- **Decision 170 on Windows:** the preset reader's Windows path is unchanged (`File::open`), and the settings tests pass on it. The pipe case itself cannot be set up on this PC: a pipe on Windows lives only under `\\.\pipe\`, and reaching it from an ordinary name needs a link, which this PC refuses to make (Developer Mode off, seen at step 22). So the Windows half rests on the code reading, as the Mac's review says.
- **Release:** golden **9 of 9**, samples **pass** (all 21, 92 s); golden files unchanged.
- **Near-black round trip** (stage 1's IH-15 decision; `measure_near_black_roundtrip`, `platform: windows x86_64`): **every row exactly the stage 1 table and the Mac's run of today**. Adobe RGB with the others at 0: swept channel 0, held channels up to 19 / 15 / 19; at 32768: up to 6 / 7 / 4, thresholds 19 / 14 / 9; at 65535: up to 15 / 14 / 12, thresholds 120 / 63 / 29. sRGB, ProPhoto and Gray Gamma 2.2: all 0. The Mac review's P2 is closed.

## 5. Where the PC differs from the Mac's review

1. **One test failed once: `remembered_film::the_last_film_chosen_is_the_one_remembered`** (first full run). It timed out after 30 s waiting for the folder's memory file to hold the last of four film choices (queue idle, no banner, no refusal). It then passed 3 times alone, **48 times out of 48** with 16 copies running at once, and in both later full runs. Not seen on the Mac. What is known: the worker writes the folder's memory and, by design, says nothing and does not try again if the write fails ("Not being remembered is no reason to bother the user", `worker.rs`), so a single refused write of the last choice would look exactly like this. A first guess, that Windows refuses to rename over a file being read, was tested and is wrong (2,000 renames under constant reading, none refused). The cause is not found; nothing was changed. If it is seen again, the next step is to log the write's error (a temporary `eprintln!` in the `RememberFolder` job was used for the later runs and removed). In the app, the worst case is that a folder starts the next scan from the film chosen before last.
2. **Test counts differ by design:** PC 1010/0/4 against the Mac's 1019/0/8. The difference is the tests that run only on macOS or only on Unix (among them the new pipe test), less the PC's Windows-only ones, as worked out at each step of the handover; the PC's four ignored are measurements run by hand.
3. **The PC stalled for a few minutes during the review** (after the second full run): new processes would not start, with 3.7 GB of 7.6 GB free. It recovered by itself; nothing in the results depended on it, and the golden check was repeated once it had.
4. **Hand checks on the PC** were mostly Billy driving the app; on the Mac, Ste's own (as the Mac's review says).

Everything else in the Mac's review was read against the PC's record and agrees: the three milestone items (S2-I1 to S2-I3) can be closed; the speed misses are recorded (the PC's is the bench `Lots.tif` 13.6); C-1 to C-4, B-1 and B-2 are fixed and their tests pass here.

## 6. Recommendation from the PC

Ste's acceptance stands on the Windows side. Before merging into `main` (of the Mac review's list, items 1, 3 and 5 are now done):
1. Settle step 5 on the PC (P1): Ste's 15-minute open-to-export run here, or a written note that his acceptance rests on the checks so far.
2. Write down P3 (offer the stage 1 spare review again, or carry it to stage 3).
3. Read the independent review when it is in.
4. Keep an eye on section 5, item 1: if the folder-memory test fails again on either machine, log the write's error before changing anything.
