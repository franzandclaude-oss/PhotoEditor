# The engine milestone review, in plain English

**Score: 9/10. Building the panel (job 10) can start.** No serious problem was found. We accept every finding.

**Fix while building job 10**
- **Pressing Auto on special film** (souped, redscale, cross-processed) should now line up the colours. Only the automatic run on opening should skip that. Today both skip it.
- **A guessed film base** loses its "estimated" warning when it is reused for the rest of a roll. It must stay marked as a guess, including after saving and reopening.
- **Bare film light taken as the border** (decision 209) should show as an inferred guess, not a measured border.
- **A wording fix** for the warning on hand-marked RAW files (decision 201).

**Later**
- The test files we made have no infrared image, so they understate how big real files are. Real infrared fixtures are added before the final speed checks.

**Your decision (30 November):** you agree with the reviewer. The target stays at 30 changes a second. The Mac's 28.6 to 29.0 with tone set is accepted as a named exception for stage 3. Every speed result will now also say the refresh rate and how often the picture was drawn coarser.

**The thin border:** our guess was wrong. The line is wide enough. Auto rejects it because it is the only candidate and nothing else backs it up. The film-base picker (job 11) is the answer for scans like that.
