# Response to the stage 3 engine milestone review

**Date:** 30 November 2026
**Review:** `docs/Reviews/PhotoEditor-stage-3-engine-milestone-review.md` (9/10; Task 10 can start with two functional fixes carried into it), snapshot `d896f5c`.

Every finding is accepted. Where each goes:

| Finding | What we do | Where |
|---|---|---|
| **S3-ENG-1** explicit Auto on special film still skips alignment | `Again` aligns; opening still skips; `DetectBase` stays base-only; one undo step; tests per flag | Task 10 |
| **S3-ENG-2** roll reuse turns `Estimated` into `Roll` | carry the source with the roll's base; badge survives save and reopen; tests check the badge | Task 10, before *Use for this roll* (Task 13) |
| **S3-ENG-M1** decision 209's ambiguity must not look measured | inferred base is shown and saved as such (simplest: `Estimated`); the bare-light case stays a regression test | Task 10 |
| **S3-ENG-M2** generated HDRi files have no infrared page | results kept, labelled RGB-only; infrared fixtures added and the memory and open runs repeated before stage acceptance; no estimates called measured | Tasks 16, 17 |

## The six questions

1. **30 a second.** Ste agrees with the reviewer (30 November, decision 215): keep 30; the tone-heavy 28.6 to 29.0 is an explicit Stage 3 exception; the 8-uploads limit stays; results print refresh rate, tile count, level, coarser fraction and both rates. This replaces our own recommendation to read the target as "at the ceiling".
2. **Decision 209.** Accepted as a disclosed inference, with M1.
3. **Decision 214.** Accepted as a liveness test.
4. **Thin border.** The reviewer measured it: a nine-line band passes the width and shape checks and is rejected for want of a second side or other evidence. Our guess in the brief (too thin) was wrong (decision 217). No threshold changes; the Task 11 base pick is the fallback.
5. **Laptop speed.** Acceptable to continue; maxima stay recorded; the laptop's coarser levels are noted when comparing.
6. **Decision 201 notice.** A separate linearity-notice predicate; a recognised linear SilverFast RAW gets no non-linear warning; `has_raw_negative_markers` is not weakened (Task 10).

Also carried: `sample_both` for scanner samples (Task 11); the before document keeps the conversion (Task 14).
