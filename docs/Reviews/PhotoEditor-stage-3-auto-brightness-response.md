# PhotoEditor Stage 3 — response to the Auto brightness letter

**3 December 2026 · Independent architecture and image-pipeline review**

**Reviewed:** branch `stage-3-negative-conversion`, pinned commit `e2cce2996578929b4126c9b58dd41246ea3a0c9d`. This response concerns the brightness decision and its evidence, rather than a fresh review of the whole application. The letter's measurements are identified as reported results; the additional clipping diagnostic below was run independently against the pinned engine. No application code or saved edits were changed.

## Executive summary

**I support A as a controlled experiment: try an explicit +1.1-stop starting exposure for newly initialised, ordinarily aligned Auto conversions. I would defer a permanent global default.** SilverFast's brighter result is a reasonable product reference for Ste's workflow, but two useful frames do not establish that a fixed lift works across the supported inputs.

There is also a material trade-off missing from the original comparison. On a fixed sample grid of Colour II, +1.1 stops increased pixels reaching white in at least one output channel from **0.42% to 5.75%**. This can affect highlight colour and detail even when average ΔE improves. It does not mean 5.75% of the picture became completely white. The experiment should include highlight inspection and Colour I, whose starting brightness was already reported as close.

If the preferred midtones need better highlight preservation, investigate **B: a separately versioned rendering curve**, keeping recipe 1 exact. Do not change Auto's per-channel endpoints merely to make the average brightness match.

## Independent check: output saturation

I loaded the three supplied raw scans through the actual loader, ran `Renderer::auto_conversion(AutoMode::Start, align=true)`, applied the returned conversion through `Develop`, and converted to the normal sRGB or Gray Gamma 2.2 output profile with `FromWorking`. Only exposure changed. Auto's bases and endpoints matched those documented in Task 16.

The diagnostic sampled every eighth native pixel in each axis, excluding the outer 2% on each edge, using exactly the same coordinates for every exposure. It counted output values at `1.0` after the actual output transform and clamp, before integer quantisation.

| Frame | Samples | Any channel at white, E=0 | Any channel at white, E=+1.1 | All channels at white, E=+1.1 |
|---|---:|---:|---:|---:|
| Grey | 208,656 | 0.101% | 0.925% | 0.925% |
| Colour II | 209,244 | 0.416% | 5.754% | 0.000% |
| Colour I | 211,864 | 0.378% | 2.227% | 0.444% |

For Colour II, the counts were **870 → 12,040** sampled pixels with at least one channel at white. At +1.2 stops the proportion was **6.185%**. Colour I's mean output L* also rose from **21.75 to 32.43** on this fixed grid: a substantial change to a frame whose original lightness was reportedly close to the reference.

**Limits:** this is a native-resolution sampling diagnostic, not a full-image clipping census, an aligned SilverFast comparison, or an independent rerun of the letter's ΔE sweep. It does not identify whether saturated pixels are harmless speculars or important textured highlights. Inspect their locations before accepting the trade-off. Internal working values remain unbounded; clipping here concerns the rendered output, not destruction of the source scan.

The relevant output clamp is in [`pe-color/src/transform.rs`, `FromWorking::apply`, lines 261–275](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/crates/pe-color/src/transform.rs#L261). The accompanying evidence bundle contains the diagnostic source, locked dependencies, exact counts, sample hashes and snapshot identity.

## Answers to the six questions

### 1. Is SilverFast's brightness a sound target?

**Yes, as an approved starting look; it is not a universal correctness standard.** Ste's preference is relevant product direction for this application. The two exposure sweeps are persuasive evidence that the current starting look is too dark for those frames. They justify a trial, rather than a claim that every negative needs another 1.1 stops.

SilverFast's output also incorporates its own rendering decisions. The density calculation is physically motivated, but the chosen print curve, density endpoints and desired display brightness are rendering choices. Keeping them fixed is not the only physically defensible outcome.

For example, recipe 1 maps normalised density `t=0.5`, at contrast 0, to linear output **0.09091** before the colour matrix; +1.1 stops makes it **0.19487**. This helps explain why a lift is plausible, but the normalised density midpoint is not a calibrated scene grey card. See [`convert/reference.rs`, formula and `Channel::work_density`, lines 5–14 and 84–98](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/crates/pe-engine/src/convert/reference.rs#L5).

### 2. A, B, C, D or E?

**A for the next experiment; B if the preferred result requires a different tone shape or better highlights.**

| Option | Preference and reason |
|---|---|
| **A — initial exposure** | Best way to test the hypothesis with a small, reversible change and existing controls. Auto choosing a nonzero exposure is reasonable: the slider accurately shows what Auto selected. The clipping increase must be reviewed before making it permanent. |
| **B — new recipe** | Appropriate if the desired result lifts mids while preserving highlight detail, or a zero-centred exposure offset becomes a firm product requirement. Requires actual recipe dispatch and separate regression coverage. A version number alone cannot preserve old rendering. |
| **C — endpoints** | Do not use as the first brightness lever. It changes the density span and, per channel, colour balance. Removing the spatial margin is not a predictable brightness control. Investigate it independently for content-dependent colour or endpoint failures. |
| **D — preference** | Defer until there is a demonstrated need for multiple starting looks. There is no need to introduce another user choice to run this experiment. |
| **E — leave unchanged** | Reasonable while evidence is collected, but the current reference curve has no special claim to being the only correct starting appearance. |

Two corrections to the proposed B levers matter: **`HEADROOM` affects only `u>1`**, so changing it alone cannot lift ordinary below-white midtones; **changing the contrast pivot alone has no effect at contrast 0**, because `p+(t-p)×1=t`. `RANGE` changes the curve's shape rather than simply adding exposure. At +1.1 stops, the neutral scalar curve reaches output 1 already at approximately **t=0.83690**. This explains the need to assess highlights. These observations follow directly from [`reference.rs`, lines 72–98](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/crates/pe-engine/src/convert/reference.rs#L72).

If a new curve is needed, test a monotonic, highlight-preserving rendering candidate against the exposure-only trial. Do not guess new constants solely to make the slider read zero.

### 3. Global lift or frame-dependent lift?

**A single explicit lift is defensible as an experimental baseline. Its universality is unproven.** Do not make it depend directly on measured film-base density: density is already calculated relative to that base, so base density alone does not identify the scene's intended brightness. See [`auto.rs`, `density`, lines 2182–2185](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/crates/pe-engine/src/convert/auto.rs#L2182).

Also avoid a rule such as “+1.1 only if the base came from Border.” A small change in border detection could then create a full-stop jump between otherwise similar frames. Include both measured-base and estimated-base cases in the trial.

If failures correlate with scene content or output saturation, a measured, bounded adaptive exposure or a different rendering curve may be justified. Establish that relationship first; automatic brightness equalisation can incorrectly brighten an intentionally dark scene.

### 4. How many frames and what kinds?

I would use **about 18 independent frames: 12 for exploration and six held out until the candidate is fixed**, drawn from at least three rolls and covering both colour negative and black-and-white. This is a practical engineering acceptance set, not statistical proof for all film stocks and scanners.

Cover ordinary daylight; warm skin and mixed light; low-key/night scenes; high-key snow or sky; backlighting; high contrast with textured whites and speculars; dense/thin or under/overexposed negatives; and scenes without a neutral highlight. Include measured borders, cropped/estimated bases and roll-supplied bases. Repeated crops of one photograph do not count as independent frames. Keep all three present frames in the regression set, even if only two are used to choose the initial candidate.

Cross-processed, redscaled and souped film need a separate policy check: the app intentionally skips initial endpoint alignment, and may reuse a compatible roll conversion. They should retain that behaviour rather than inherit an ordinary-film lift accidentally. The relevant paths are [`session.rs`, `starting_conversion`, lines 865–879](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/crates/pe-app/src/session.rs#L865) and [`session.rs`, Auto job alignment policy, lines 2807–2823](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/crates/pe-app/src/session.rs#L2807).

Acceptance should combine Ste's judgement of correctly colour-managed comparisons, held-out brightness improvement, inspection of textured and coloured highlights, and a record of any frame that needs a different exposure. A lower average ΔE alone is insufficient. A second viewer would be useful; it need not prevent Ste from choosing the intended look.

### 5. Are there flaws in the comparison method?

The real engine/export route, linear-light reduction and reported per-tone results are good foundations. The exposure sweep is valid: **`SF_EXPOSURE` changes the stored conversion setting before rendering and export**, rather than multiplying an already encoded picture. See [`silverfast-benchmark/src/main.rs`, lines 122–146](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/spikes/silverfast-benchmark/src/main.rs#L122).

I would address these limitations before using the comparison to choose a permanent default:

1. **Freeze alignment and the overlap mask across the exposure sweep.** `compare` calls `align` for each result, and alignment maximises L* correlation. Exposure changes that signal, so the best alignment and included pixels can change. Inspect registration at edges, and retain full-resolution highlight checks alongside quarter-size scores. See [`align`, line 355](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/spikes/silverfast-benchmark/src/main.rs#L355) and [`compare`, lines 474–505](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/spikes/silverfast-benchmark/src/main.rs#L474). The 2% spatial crop is reasonable for this diagnostic, provided the same picture area is scored for every candidate; it is distinct from Auto's percentile cutoffs.

2. **Verify input profiles rather than assuming them.** `read_grey` ignores ICC tags and assumes sRGB or Gamma 2.2. I verified that both supplied full-frame colour positives carry `sRGB IEC61966-2.1`, so the sRGB assumption is supported for these files. The grey positive is untagged; the reported SilverFast gamma metadata supports Gamma 2.2, but that remains an interpretation to confirm before calibrating the engine against it. See [`read_grey`, lines 199–225](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/spikes/silverfast-benchmark/src/main.rs#L199).

3. **D65 is not, by itself, the explanation for the brightness gap.** The tool decodes sRGB to linear RGB and computes Lab with a shared D65 reference. That is internally consistent for this comparison. If checking against ICC/LittleCMS Lab values, use the D50 PCS and appropriate adaptation on both sides; do not mix those conventions. See [`lab`, lines 605–620](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/spikes/silverfast-benchmark/src/main.rs#L605), the [ICC sRGB encoding specification](https://registry.color.org/rgb-registry/srgb), and [ICC guidance on transformation to the PCS](https://registry.color.org/rgb-registry/icctransform).

4. **The ΔE 1.93 fit does not establish one shared curve.** `fit` learns three independent 32-bin channel curves from the same image on which `mean_de` evaluates a subset of pixels. That is an in-sample result, not validation on another frame. Fit an explicitly shared curve and evaluate on held-out frames before claiming that C3 alone explains the residual. Likewise, small *mean signed* a*/b* differences can conceal cancelling local colour errors. See [`fit`, lines 1073–1121](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/spikes/silverfast-benchmark/src/main.rs#L1073) and [`mean_de`, lines 1050–1056](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/spikes/silverfast-benchmark/src/main.rs#L1050).

5. **Correct the grey comparison sheet before using it to judge the look.** It writes L* multiplied by 2.55 directly as ordinary 8-bit grey display values. That is an L* visualisation, not a faithful Gamma 2.2 or sRGB rendition of the two images. Encode the actual luminance for display and tag the intended profile; keep the difference panel separately labelled. Numeric ΔE is unaffected by this display issue. The colour sheet encodes sRGB but also lacks colour-space metadata. See [`compare`, lines 518 and 592–598](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/spikes/silverfast-benchmark/src/main.rs#L518) and [`write_png`, lines 894–900](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/spikes/silverfast-benchmark/src/main.rs#L894).

6. **Add output saturation counts and highlight inspection.** Record any-channel and all-channel saturation separately at native resolution, per-channel colour differences and per-tone brightness. Quarter-size averaging can hide small saturated details. Treat “ΔE below 2 is hard to see” as a rough heuristic, rather than a universal acceptance threshold. Establish a resampling/registration noise floor before interpreting the remaining ΔE as engine error. As a separate benchmark validation, the [Sharma–Wu–Dalal reference test pairs](https://www.hajim.rochester.edu/ece/sites/gsharma/ciede2000/) can verify the ΔE implementation; I did not run those pairs in this review.

### 6. Should Colour I's cast block the brightness change?

**Investigate the cast separately, but retain Colour I as a regression case for the brightness decision.** There is not yet enough evidence to assign the cast to the estimated base, to per-channel endpoint normalisation, or to SilverFast's preferred warm rendering. A global linear exposure gain cannot by itself repair an incorrect channel ratio before output clipping.

Repeat Colour I with a trusted base from a genuinely compatible roll or a measured clear film area, holding the other variables fixed. Then investigate endpoint policy independently. Do not replace the estimator merely to match one warm scene, or relax border validation to force a measured-base label.

The cast need not block the reversible experiment. However, an unacceptable brightness or highlight regression on a supported input should block adopting that candidate globally. Calling a scene unsuitable for tuning does not make it unsuitable for testing.

## Safe implementation contract for the experiment

The existing separation between the render recipe and Auto's chosen settings is useful. Put an explicit, named initial-exposure policy around the aligned initial result in [`convert/auto.rs`, `finish`, lines 2189–2222](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/crates/pe-engine/src/convert/auto.rs#L2189). For this trial:

- Apply the candidate once to successful ordinary aligned initialisation (`Start`, or the equivalent no-current initialisation). Test both measured and estimated bases.
- Preserve the current exposure exactly for `Again` with an existing conversion; never add another 1.1 each time Auto is pressed. `DetectBase` must also preserve the existing exposure.
- Preserve special-film initialisation, compatible roll reuse, presets, copy, reopening, failure fallback and Reset semantics. A deliberate neutral Reset may still mean exposure 0; document its distinction from Auto's selected starting values.
- Do not change `Conversion::default`, `Conversion::neutral`, recipe-1 constants or old stored exposure fields. Persist the chosen initial settings so reopening does not rerun a new default over them.
- Keep recipe-1 rendering goldens unchanged. Update and test initialisation expectations separately, including repeated Auto, Detect, save/reopen and special-film behaviour. The present preservation branches are already explicit in `finish` and should remain so.

If B is later chosen, implement rendering dispatch by the stored recipe and retain recipe 1 bit-for-bit. [`Conversion::recipe` and validation](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/crates/pe-engine/src/convert/mod.rs#L115) provide version identification, but the current [`Channel` implementation](https://github.com/franzandclaude-oss/PhotoEditor/blob/e2cce2996578929b4126c9b58dd41246ea3a0c9d/crates/pe-engine/src/convert/reference.rs#L61) has one set of constants. Raising `RECIPE` to 2 and replacing those constants is insufficient. New documents may select the new recipe; existing documents should not migrate automatically.

## Next useful step

**Prepare one review sheet using the corrected display encoding: current Auto, +0.7, +1.0, +1.1 and +1.2 stops, alongside SilverFast, for all three existing frames.** Use fixed geometry, include native-resolution crops of textured and coloured highlights, and mark pixels reaching output white. Have Ste choose the preferred balance of midtone brightness and retained highlights. This is the quickest way to determine whether exposure alone is acceptable or a different curve is needed.

Then run the selected candidate on the broader acceptance set and its held-out frames. Accept a permanent starting policy only after that evidence and the state-preservation checks above. There is no reason to redesign C4 or add a Look preference before this experiment answers the narrower question.

## What looks good

The authors measured rather than immediately changing constants, disclosed the small sample, and repeated the benchmark on Mac and PC. The benchmark uses the real conversion and export path; `Develop` centralises rendering across the application's consumers. Auto's existing `Again` and `DetectBase` branches already preserve manual exposure. These are strong foundations for a contained calibration change.

## Verification record

- Read the letter, Task 16 results and the relevant Auto, reference-curve, application initialisation, benchmark, `Develop` and output-transform code at the pinned commit.
- Built and ran the isolated review diagnostic in release mode, offline with locked dependencies, against the three supplied raw samples. The reviewed engine source was not modified. Exact counts and identities are in the evidence bundle.
- Checked the supplied positive TIFFs' embedded profile metadata and computed the scalar curve values quoted above.
- Did not independently repeat the full ΔE sweep, inspect the PC-local comparison images, run the whole application test suite, or establish a calibrated viewing judgement. These are deliberately not claimed as completed validation.

**Disposition: proceed with the controlled brightness experiment; defer a permanent global default and any recipe change until the highlight and broader-frame evidence is available.**
