# In-house review of the stage 2 plan

**Date:** 14 November 2026
**Plan reviewed:** `docs/superpowers/plans/2026-11-14-stage-2-tone-and-colour.md` as first written (`1ff96c3`, branch `stage-2-tone-colour`).
**How:** three read-only reviewers, each checking its findings against the code at `1ff96c3`:
- **A:** the engine side and the tone maths (Tasks 3–10);
- **B:** the app (Tasks 1, 2, 11–19);
- **R-C:** safety, file formats, tests and coverage across the whole plan.

Billy spot-checked the gravest claims in the code before accepting them: the format 2 migration path, golden regeneration, the worker dropping tiles on a new generation, and the strip's arrow keys.

**Outcome:** every finding is accepted. Some are answered by a stated decision rather than a change, as noted. The revised plan marks each where it applies, for example *(B1)*.

## The findings that would have broken things

| ID | Severity | What was wrong | What the plan now does |
|---|---|---|---|
| R-C2 | Must fix | After the format bump, `read_older` handles only format 1, so **every existing format 2 edits file, and its `.bak`, would read as damaged** | An explicit 2 → 3 migration through `Sidecar`'s own reader; a fixture written by the stage 1 code; the tests that hard-code 2 updated (Task 3) |
| R-C1 | Must fix | `PE_REGEN_GOLDEN=1` rewrites **all** golden files, so making the two new ones would silently overwrite stage 1's | Regenerate by file name only; refuse to overwrite an unnamed file; `git diff --exit-code` on stage 1's three after every rendering task (Global Constraints, Task 8) |
| B1 | Must fix | Each drag step starts a new tile generation and the worker drops older tiles, so **during a drag the picture would not update until the mouse stops**. Task 9's bench would have passed regardless | Generation pacing during drags; a test where documents change faster than tiles finish; the bench drives the real drag path (Task 9) |
| B2 | Must fix | The worker and GPU cache have one tile stream; **split view's before and after tiles would cancel each other**, and a missing after tile could be drawn from the before image | Two named streams in the worker, the requests and the GPU cache key; budgets split; the before document built once (Task 17) |
| B3 | Must fix | The photo strip takes the arrow keys whenever nothing has focus, so **nudging a curve point would open the next photo** | The editor takes focus on click; `+`/`−` for next/previous point, as Photoshop; a test that arrows in the editor don't change photo (Task 13) |
| B4, R-C11 | Must fix | A slider still held after a photo switch, version switch or Undo would **edit the other photo, or redo what was undone** | Drag tokens (photo, version, drag id) checked by the session; drags ended on Undo, switch, close, and any frame with no button down (Task 11) |
| B5 | Must fix | A late eyedropper sample carried no photo or document, so it **could edit the wrong photo** | Every sample job and reply carries photo, version and document; stale replies dropped; edit worked out against the current document (Task 12) |
| R-C3 | Must fix | The bounded list reader lives in pe-sidecar, which pe-engine can't use, so the curve-point limit could only be checked **after** the list was built (the IH-14 pattern) | `bounded` moves to pe-engine; `Curve` has its own bounded reader (Task 3) |
| A1 | Must fix | Range checks written as exact float differences fail for values the app itself makes, so **a curve saved from the editor would reopen as a corrupt file** | Checks on the 0–255 grid, rounded; a test over every spacing the editor can make (Task 3) |
| A2 | Must fix | A colour photo turned black-and-white stayed three channels: it couldn't be written grey, the app's export window would disable Export, and **the colour speckle stage 1 fixed would come back** | Black-and-white without toning is one channel; one channel count everywhere, including the app's two callers; neutrals stay exact (Tasks 7, 8) |
| A3, R-C10 | Must fix | The per-channel table was indexed by linear value: **errors near a Levels black point were about an 8-bit step at gamma 2, and 0.3 at gamma 9.99**, and the test grid never sampled there | The table is indexed by perceptual value; an honest tolerance; dense test points where it is hardest (Task 7) |
| A4 | Must fix | A fast display path, if needed, breaks the frozen display hashes. Stage 1's figures put a fit-view redraw at **about 9 a second on the laptop before any tone work** | The display-tile hashes are re-baselined once, in their own commit, if the fast path is built; exports and previews never use it. The fast path checks itself against Little CMS and refuses profiles it can't match (Task 9) |

## Should fix and minor

| ID | Finding | Done |
|---|---|---|
| A5 | Table output, out-of-range rules, and grey scans' R/G/B channels unclear | Table outputs perceptual; no table when Levels and Curves are neutral (balance unclipped); grey uses master only (Task 7) |
| A6 | Luminance weights applied to encoded values | `L = encode(Y)` with linear `Y`; saturation and toning keep linear `Y` exactly (Task 6) |
| A7 | Toning under-specified | Direction, strength scale, exact luminance and a smooth split crossfade defined (Task 6) |
| A8 | Hue space unstated | Hues measured in sRGB; skin range and presets read as sRGB (Task 6, C5, C8) |
| A9 | B&W filters on ProPhoto channels barely darken a sky (about 0.3 stop) | Mix on Rec.709 primaries; new preset values; a test that a red filter darkens an sRGB sky by at least a stop (Task 6, C4) |
| A10 | Where tone runs in export | Inside the parallel band, before the Resizer; a toned 120 export timed early (Tasks 8, 9) |
| A11 | Bench left out the histogram and the stage build | Both in the bench; the histogram runs after the visible tiles land (Tasks 9, 10) |
| A12 | Clipping at exactly 0 and 1 flickers in f32 | A half-16-bit-step margin; clipping judged in the working space, stated (Tasks 10, 12, C9) |
| A13 | Screen-against-export tolerance too loose | Exact equality (Task 8) |
| A14 | Vibrance factor could go negative; Levels division by zero; C7 wording; golden "exact" vs ±2; `decode` test at 0; spline overshoot; grey histogram when toned | All fixed in place |
| B6 | Export re-ask had no plumbing; the UI-thread exception list was incomplete | Typed export failure; the session asks again in the top bar with a fresh check; every stage 1 UI-thread exception named (Task 1, Global Constraints) |
| B7 | "Generation" ambiguous; the fit level unreadable outside the viewer | Named as the viewer's; `Viewer::generation()` and `fit_level()`; the histogram keyed by document, not generation (Tasks 2, 10) |
| B8 | The screen-profile badge wouldn't clear on a real sRGB read | The fallback flag is kept apart from the profile (Task 2) |
| B9 | Toning on a colour photo with B&W off undefined | Skipped, in the stage and in `is_identity` (Tasks 7, 16) |
| B10 | Preset rules loose (unknown groups accepted; "previous photo" vague; worker jobs undefined; a test that couldn't fail) | `deny_unknown_fields`; what is remembered and when; jobs defined; the test replaced (Task 18) |
| B11 | Shortcuts: Colour Balance is Cmd+B in Photoshop; matching order; Shift+`\` is `Key::Pipe`; holding needs `key_down` | All taken (Tasks 17, 19) |
| B12 | Stale curve selection; Alt-drag clipping in Levels; cache trim and in-progress files; autosave wording | All taken (Tasks 11, 13, 19) |
| R-C4 | The curve-limit test couldn't fail | Its own binary watching only the curve parse (Task 3) |
| R-C5 | NaN and out-of-range values could reach the document (eyedroppers, gamma), making every edit look like a change and every save fail | `Tone::make_valid`, used by panels, eyedroppers, presets and `PhotoState::edit`; extreme-sample tests (Global Constraints, Tasks 3, 12, 14) |
| R-C6 | S2-F1: no state for "something there but unusable"; the worker needed the engine's own test; UI-thread work in the window | `DestinationNow::Unusable`; public `destination_now`; all three file calls move to the worker (Task 1) |
| R-C7 | S2-F2 tests couldn't be placed where planned | Inline test plus a hook forcing the copy path; the exFAT disk-full run recorded (Task 1) |
| R-C8 | Preset files: unsafe write pattern, unbounded listing, no format rule | Random temporary file, no-replace install, refusal of names in use or reserved; regular files only, capped; newer format named; never deletes (Task 18, C13) |
| R-C9 | Cache trim had no fence | Absolute system path only; link checks; no recursion; only the cache's own file names (Task 19) |
| R-C12 | Which machine's identity hashes | Per-OS hashes, Windows recorded on the PC before the change (Task 8) |
| R-C13 | "Too new" assumed, not observed | The stage 1 code run against a format 3 file, recorded (Task 3) |
| R-C14 | A curve-point limit changes a confirmed design call | Put to Ste, who agreed a limit on 14 November and asked for no more than needed: 16, a little above Photoshop's 14 (C12) |
| R-C15 | `FilmSetup` needn't drop `Eq` | Only `EditDoc` drops it (Task 3) |
| R-C16 | Open-time targets left out of acceptance | Added (Task 20) |
| R-C17 | Fast display path's safety | Self-check against Little CMS on build; refuses non-zero black points and curves it can't invert (Task 9) |
| R-C18 | Running out of `.replaced` names found only after a full export | `can_keep_old`, checked before exporting (Task 1) |

## Needing Ste

- **C12** changes a confirmed design call ("unlimited" curve points). Ste agreed a limit on 14 November and asked for no more than needed; it is 16, a little above Photoshop's 14.
- New calls from this review: **C13** (a preset name in use is refused, never replaced), **C14** (`+`/`−` between curve points), **C15** (a toned photo can't be written greyscale).
- Changed calls: **C4** (new black-and-white values, on standard primaries), **C7** (wording), **C9** (Alt-drag added).

## Next

The independent review of the revised plan, if Ste wants it, as for stage 1. Building starts only on Ste's say-so.
