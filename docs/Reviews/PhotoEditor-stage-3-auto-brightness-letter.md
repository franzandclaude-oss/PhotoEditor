# Letter to the outside reviewer: should Auto negative conversion be brighter?

3 December 2026. From Ste (owner) and Claude (PC session). Branch `stage-3-negative-conversion`. Full numbers are in `docs/superpowers/plans/2026-11-28-stage-3-results.md` (sections "Task 16"). No engine code has been changed for this question.

Dear reviewer,

We would like your view on one design question before we change anything.

## 1. The question

The editor's **Auto** conversion turns a raw film-scan negative into a positive picture. We compared it with **SilverFast**'s own conversion of the same scans. The colours are mostly close. **Auto is about one stop darker.** Ste, looking at the pictures side by side, prefers SilverFast's slightly brighter look.

**Should we make Auto about 1.1 stops brighter, and if so, where in the engine should that change live?**

## 2. What we measured

Method: both files are read as sRGB (grey as Gray Gamma 2.2), aligned by correlating lightness, compared at quarter size with the outer 2% left out, scored with CIE ΔE 2000. Auto is run exactly as the app runs it (same engine route, exposure 0, contrast 0). Mean ΔE of about 2 or less is hard to see; 10 is plainly different.

| Frame | Border measured by Auto? | Mean ΔE as it is | Lightness (L\*) editor minus SilverFast | Best added exposure | Mean ΔE there |
|---|---|---|---|---|---|
| Grey (black and white) | yes | 7.85 | −10.1 | +1.2 stops | **1.28** |
| Colour II (full frame) | yes | 10.67 | −12.1 | +1.2 stops | **4.01** |
| Colour I | no (base estimated) | 9.09 to 10.18 | −1.2 to −1.4 | not applicable | not applicable |

- On the two frames where Auto found a real film border, the difference is repeatable: a shared tone curve, about 1.0 to 1.3 stops, with the colour balance right (colour II: a\*, b\* within 1.5 of SilverFast). Per-channel tone curves reduce colour II to ΔE 1.93, so the gap is mostly one curve shared by all three channels.
- Exposure sweep (tool only, engine untouched): grey 7.85 → 1.55 at +1.0 → **1.28 at +1.2**; colour II 10.67 → 4.46 at +1.0 → **4.01 at +1.2** → 4.66 at +1.4. Both bottom out near +1.1 to +1.2.
- **Colour I is a bad sample** (Ste's words): the base was guessed because no border was confirmed, and the scene has few highlights. Its brightness was close but it had a cool cast against SilverFast's warm skin. We have left it out of the decision. It does hint that Auto's per-channel white point (each channel's 99.9th percentile goes to white) may pull warm scenes toward neutral, which we have not tested further.
- Only **three frames** in total, one of them discarded, so the evidence is thin. Only one person (Ste) has judged the pictures, and only by looking, not on a calibrated process.

## 3. How the engine works, in the part that matters

- The print curve ("C3", `convert/reference.rs`) has `RANGE = 2.0` and `HEADROOM = 1.0`. It is versioned as `RECIPE = 1`. **Stored edits and the golden tests depend on recipe 1**, so changing its constants silently would change old saved pictures.
- Auto's end points ("C4") put each channel's 0.1% and 99.9% density points at black and white, less a 2% margin.
- Auto currently starts with exposure 0 and contrast 0; those are user sliders.
- Auto only trusts a border when two or more sides agree (a single side needs more than bare light). On full-frame colour I it found none even with a wide border, because the bands were thin and the sides disagreed.

## 4. Ideas for solutions

**A. Raise Auto's starting exposure to about +1.1 stops.**
Auto would set `exposure = +1.1` on its result. Smallest change. Reversible. Touches only new Auto results; old stored edits and golden tests for the manual path are unaffected. Downside: the slider no longer reads 0 at the neutral point, "exposure 0" stops meaning "the reference print", and it is a patch on the symptom. If the white point is later found to be wrong, the lift will be compensating for it.

**B. Brighten the print curve itself as a new recipe (`RECIPE = 2`).**
Change `HEADROOM`/`RANGE`/pivot so the curve renders about a stop brighter, keep recipe 1 for stored edits, and let new edits use recipe 2. Cleanest: slider stays at 0 and the neutral picture is the brighter one. Cost: a second recipe to maintain, migration rules for stored edits, golden tests for both, and more review.

**C. Change Auto's white point (C4) instead.**
Take the white at a lower percentile, or drop the 2% margin, so the picture brightens by its own content. Adapts to each frame (a dark scene would brighten more, a bright one less) which may be right or wrong. Risk: it also moves the per-channel balance, and we have one frame (colour I) suggesting that path is where the colour cast comes from. Needs many more frames.

**D. Make it a user preference.**
Offer a "Look" setting (Reference / SilverFast-like) that is A or B behind a switch. Honest about the taste element; extra surface to test and explain.

**E. Do nothing, and leave brightness to the slider.**
Auto stays the physically derived reference; people brighten by hand. Justified only if "Auto matches SilverFast" is not a product goal.

Our lean: **A first** (cheap, testable on all frames, easy to undo), **then B** if the lift survives more frames and the +0 neutral point is wanted, and **C only if** the frames show the darkness varies with content. We have not decided.

## 5. What we would like you to tell us

1. Is matching SilverFast's brightness a sound target for Auto, or is "a taste of one owner on three frames" too weak to move an engine default?
2. A, B, C, D or E, or something we have not thought of, and why?
3. If A or B: is a single global lift defensible, or does it need to depend on the frame (for example on measured border density)?
4. How many frames, and of what kinds (dark, bright, high contrast, cross-processed), would you want before accepting the change?
5. Do you see a flaw in the method (the alignment, the 2% crop, scoring in sRGB with D65, the exposure sweep applied after Auto)?
6. Whether colour I's cast should block the change or be treated as a separate bug about the base and white point.

## 6. Where to look

- Results and tables: `docs/superpowers/plans/2026-11-28-stage-3-results.md` (Task 16, including "exposure sweep" and "channel fit").
- Tool: `spikes/silverfast-benchmark` (`run`, `fit`, `profile`; environment overrides `SF_EXPOSURE`, `SF_BASE`, `SF_LINK`, `SF_CONTRAST`).
- Pictures: `compare.png` files for each run are local to the PC scratch folder; samples are in `samples/Raw/` (raw files zipped, and split in two for colour II).
- The Mac (Billy) has repeated the grey and colour I runs and matched the PC.

Thank you.
Ste and Claude
