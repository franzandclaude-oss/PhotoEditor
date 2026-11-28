# PhotoEditor — Stage 3 plan review, plain English

**28 November 2026. Both the technical plan and its plain version reviewed.**

## Executive Summary

**Plan score: 8/10. The direction is good, but I recommend a focused revision before approving the Stage 3 build.** Stage 2 remains signed off.

The proposed shared image pipeline, preservation of original scans and engine-first approach are strong. The technical detail also improves the explanation of colour handling: Adobe RGB describes the positive produced by conversion, rather than a label simply attached to the raw negative.

I found seven correctness contracts that need correcting, plus a cache-integration follow-up. A supplementary in-house review appeared while I was working; I checked its major risks against the source and incorporated the confirmed points. These are issues in the plan and its proposed maths, not a claim that unfinished Stage 3 software has already failed production testing.

## Blockers / Critical Risks

1. **Precision between conversion and the colour matrix:** exact individual table entries do not ensure the finished image is accurate. A small isolated rounding difference in the proposed layout becomes a visible blue-channel difference after a strong Levels adjustment. Keeping more precision until the conversion's output would address this; the technical report supplies the reproduction.
2. **Black/White rules conflict:** some permitted settings can never reach the promised white point. At +1 stop exposure, the proposed White rule gives twice the brightness that its test expects. Define the intended behaviour and handle impossible requests explicitly.
3. **Sampling changes meaning:** averaging raw negative measurements and then converting them can give a very different answer from averaging the converted positive. Conversion tools and the existing positive-image tools need the appropriate sample product.
4. **A late Auto answer can replace newer edits:** the plan currently permits this after the user changes the conversion or trim. Background results must respect newer decisions.
5. **The film-base tool needs access to the hidden border:** once trimming hides it, the tool needs a temporary full-scan view. Where no border exists at all, a compatible known base or an identified estimate is needed instead.
6. **Parallel table construction under the renderer lock risks freezing the app:** build the plan without holding that lock, or construct it sequentially. This confirms the in-house concern.
7. **An opaque pixel can become an extreme positive value:** putting the proposed value through the existing resize filter produces severe overshoot. The conversion needs a controlled highlight shoulder/headroom policy before resizing.

These corrections should be made in the plan before their respective implementation tasks. None demonstrates a new security breach or damage to the original scan files. The in-house migration warning also needs carrying through: preserve existing saved edits rather than accidentally resetting them when adding format 4.

## Moderate Improvements

Make the speed cache's ownership lifetime and byte budget explicit. A complete per-drag lifetime can keep reuse safe; I have not demonstrated a stale-cache bug in completed code. Keep track of whether a film base was measured, reused or estimated, including after reopening. Make roll/preset reuse deliberate. Test automatic border recognition on difficult scenes, and assess the real benchmark pair before fixing the default appearance. Reuse unchanged conversion plans during ordinary tone editing and measure the complete opening/drag time on both machines.

**Next useful step:** revise the seven correctness contracts and their tests, incorporate the accepted in-house changes and cache follow-up, settle the choices below, and return the amended technical/plain plans for a focused check. The engineering handoff includes the small mathematical reproductions. There is no need to reopen the historic Stage 1/2 review work.

## What Looks Good

The plan preserves the original scans, keeps most processing out of the interface, uses one image pipeline, handles B&W efficiently and puts the engine and its speed checks before the full controls. Those are sound foundations.

## My answers to all 15 choices

### C1 — One Temperature/Tint pair

**My preference: Keep.** Use the existing Colour Balance panel; do not add a second Temperature/Tint pair.

**For:** One familiar set of controls reduces ambiguity and uses the existing Stage 2 behaviour.

**Against:** Adjusting a finished positive does not necessarily resolve every conversion-related cast.

### C2 — Linear Adobe RGB after conversion

**My preference: Conditional yes — clarified by the technical plan.** Accept linear Adobe RGB as the defined rendering space of the positive, followed by the explicit matrix into linear ProPhoto.

**For:** Task 4 now clearly places per-scanner-channel conversion before the matrix. This resolves the concern that raw measurements might merely be relabelled Adobe RGB.

**Against:** This is a chosen rendering model, not proof that scanner dye responses produce calibrated Adobe RGB colours. A grey ramp alone cannot establish colour accuracy.

### C3 — Default print curve and contrast pivot

**My preference: Modify contrast; keep the curve provisional.** Prefer contrast that pivots around a chosen middle tone, with a gentle toe and controlled highlight shoulder.

**For:** A middle-tone pivot better separates contrast from exposure; a bounded shoulder also prevents opaque dust measurements from becoming enormous positive values.

**Against:** The proposed white-anchored formula is simple and keeps its endpoints fixed, but at t=0.5 contrast −50 gives about 0.2403 and +50 about 0.009901: a 4.60-stop change in the middle. A different pivot needs a new explicit formula and reference tests.

### C4 — Per-channel 0.1% and 99.9% endpoints

**My preference: Modify.** Treat these percentiles as an initial Auto recipe, not a universal neutrality rule.

**For:** Percentiles resist isolated extreme pixels better than raw minima/maxima, and excluding the film border is sensible.

**Against:** Sunsets, fog, coloured lighting and predominantly single-colour scenes may lack neutral endpoints. Independently stretching channels can change intentional colour relationships.

### C5 — Trim only raw scans

**My preference: Keep, including raw slides.** Accept the technical plan's scope: automatic trim for raw negatives, manual trim for raw negatives and raw positives; developed-photo cropping stays in Stage 7.

**For:** This addresses film borders without pulling the full cropping feature forward. Source-coordinate storage is appropriate.

**Against:** A guessed border or a blanket inward margin can hide real picture content, and different trimming availability may initially be unfamiliar.

### C6 — Special film skips automatic scene correction

**My preference: Keep the intent; change inheritance.** Skip scene-neutralising Auto for Souped, Redscale and Cross-processed film. Reuse a deliberately chosen compatible roll conversion, not simply the last edited frame in a folder.

**For:** This protects intentional colour effects and supports a consistent roll workflow.

**Against:** A folder may contain mixed rolls, mixed treatments or different scan settings. Reusing whichever conversion happened to be last makes the initial result depend on browsing history.

### C7 — Film-base, Black and White eyedroppers

**My preference: Keep, with corrected sampling and endpoint rules.** Use these three conversion tools and retain grey correction in Levels/Colour Balance.

**For:** The roles are distinct; the proposed 5×5 sample is already an improvement over a single noisy pixel.

**Against:** The current plan hides the film border after trimming, does not separate raw and positive sampling, and promises a white result inconsistent with nonzero exposure.

### C8 — Missing-border fallback

**My preference: Modify.** Use a known compatible roll base when available; otherwise show a clearly identified estimate with a usable alternative.

**For:** Tightly cropped scans can still open as positives, and a measured base from the same setup can be valuable.

**Against:** Scene-derived estimates can be wrong. A scan with no border cannot be corrected by asking the user to click a border that does not exist.

### C9 — Working message during initial Auto

**My preference: Keep.** Show a short working message in the viewer while keeping the application responsive.

**For:** It explains the delay and avoids flashing an orange negative.

**Against:** A message that flickers during browsing is distracting; a failed, cancelled or discarded job could otherwise leave the viewer waiting indefinitely.

### C10 — Initial Auto as the Undo baseline

**My preference: Keep the baseline; replace the late-result exception.** Use a short initialization state in which current-photo edits wait, navigation/cancellation remain possible, and the completed initial conversion establishes the starting point. Drop stale results.

**For:** Normal Undo will not unexpectedly reveal an orange negative; the initial job cannot overwrite newer manual conversion choices.

**Against:** Temporarily unavailable edit controls add a small delay, so failure/cancellation must have a clear exit. The original late-merge rule is more permissive but can replace newer choices.

### C11 — Auto, Reset and Off behaviour

**My preference: Modify Auto; retain the other ideas with explicit semantics.** Initial Auto starts neutral. Later Auto recalculates its analysis while retaining manual exposure, contrast and balance; Reset deliberately restores defaults while retaining base and trim.

**For:** There is a clear difference between recalculating an estimate and discarding a user's adjustments. Keeping a known base avoids repeated measurement.

**Against:** A complete Auto reset is simpler and offers a predictable fresh start, but can unexpectedly erase careful adjustments or manual trimming.

### C12 — Before retains conversion and trim

**My preference: Keep.** Before should be the current converted positive with Stage 2 tone tools bypassed, with the same trim.

**For:** It supports a meaningful everyday comparison without an orange-negative distraction or changing composition.

**Against:** It will not compare two different conversion settings, because both views retain the current conversion.

### C13 — Film-stock presets contain the base, never trim

**My preference: Never copy trim; make base reuse deliberate.** A roll/scanner conversion preset may include its measured base. A general film-stock starting preset should not silently impose an unrelated measurement.

**For:** Reusing a compatible roll conversion saves work and can improve consistency; excluding frame-specific trim is correct.

**Against:** The whole conversion also includes scene-specific exposure and endpoints. A preset named for a film stock sounds more general than a snapshot from one photograph.

### C14 — Negative thumbnails until first conversion

**My preference: Keep for Stage 3.** Leave unopened scans as negatives and update the stored preview after a conversion actually exists.

**For:** It avoids analysing every frame just to populate the strip and supports conversion once on first open.

**Against:** A mixture of negative and positive thumbnails is harder to browse and less visually consistent.

### C15 — Exposure ±3; contrast and balance ±100

**My preference: Keep as initial ranges.** Use these ranges initially, with useful fine control near zero and numeric entry.

**For:** They are familiar and avoid overly sensitive sliders. The technical plan now supplies concrete exposure/contrast mappings and step sizes.

**Against:** Difficult negatives may need more than three stops, while a balance limit expressed as ±0.2 density may be too restrictive in some channels. The advertised range does not itself prove valid reachable endpoints.
