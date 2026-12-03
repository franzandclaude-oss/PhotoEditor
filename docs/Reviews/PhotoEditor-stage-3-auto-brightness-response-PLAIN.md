# Plain version: the reviewer's answer on making Auto brighter

3 December 2026. Short version of `PhotoEditor-stage-3-auto-brightness-response.md`.

**The answer in one line.** Try option A (Auto starts about 1.1 stops brighter) as an **experiment**, but do not make it permanent yet.

**The new thing we had missed.** Brighter is not free. On the second colour frame, the share of pixels that reach pure white in at least one colour rises from **0.4% to 5.8%** at +1.1 stops. On the colour I frame it goes from 0.4% to 2.2%. On the grey frame, 0.1% to 0.9%. The average colour difference hid this. So we have to look at the bright parts of the pictures, not just the numbers.

**Option by option.**
- **A (start brighter):** yes, as the next experiment. Small and easy to undo. Auto would apply it once, when it first converts a picture. Pressing Auto again, or Detect, must keep whatever exposure you have set.
- **B (new curve):** only if you like the brighter middle tones but the highlights suffer. Two of our ideas for it were wrong: changing `HEADROOM` alone cannot brighten ordinary tones, and moving the contrast pivot does nothing at contrast 0. A new curve also needs the engine to keep the old one exactly for old saved pictures, which is more than bumping a version number.
- **C (change Auto's white point):** not as the first lever. It also moves the colour balance.
- **D (user switch):** not yet.
- **E (do nothing):** fine while we collect evidence.

**Fixed or per-picture lift?** A fixed lift is fine as a trial. Do not tie it to the film base density, and do not apply it only when a border was found: a small change in border detection would then make a full-stop jump between similar pictures.

**How many pictures?** About **18** from at least three rolls, **12 to explore with and 6 kept back** to test the final choice. Cover daylight, skin and mixed light, night, snow or bright sky, backlit, high contrast with bright textured areas, thin and dense negatives. Cross-processed, redscale and souped film keep their own rules; they must not pick up the lift by accident. (We would start with 6 to 8 tonight and build up.)

**Faults in how we measured.**
- We re-aligned the two pictures for every exposure; the alignment should be fixed once and kept.
- The "one curve explains it" result was scored on the same picture it was fitted on, so it proves less than we said.
- The grey side-by-side picture was drawn wrongly (lightness times 2.55, not true brightness), so it was not a fair look. The numbers are not affected.
- Clipping (pixels at white) should be counted and shown as part of every test.

**Colour I's cast.** Look into it separately; do not let it block the experiment. But keep colour I in the tests: if +1.1 makes it clearly worse, that counts against A.

**What they asked us to do next.** Make one review sheet: current Auto, +0.7, +1.0, +1.1, +1.2 stops next to SilverFast, for all three frames, with close-ups of bright areas and pixels at white marked. Ste picks the best balance of bright middle tones and kept highlights by eye. Then try the choice on the bigger set.
