# PhotoEditor — Verification of the Round 4 Response

**Date:** 13 November 2026  
**Reviewed response:** `2026-11-13-response-to-round-4-review.md`  
**Code checked:** `f59faab1f0457945c4f07dc57a8756a06bfafcfb`, local PhotoEditor checkout.

## Executive Summary

The response is constructive and accurately explains most changes and remaining work. I checked the actual changes and independently reproduced its **316 passing tests, 0 failures, 2 ignored** on this Mac, using an isolated source copy without the private samples.

**The two counter findings can be closed for the code and Mac scenarios checked. The two profile findings remain partially open.** Windows verification is still outstanding. This is targeted verification of the response, not a new whole-product production-readiness score.

Two additional tests fail on this commit: one confirms the response's acknowledged undo/size gap; the other exposes a remaining profile-request race when a version is deleted. The original checkout was not modified.

| Finding | Verification status |
|---|---|
| R4-B1: save counters across reloads | Addressed in code; original and expanded regressions pass on Mac. Windows pending. |
| R4-B2: malformed counter overflow | Addressed by validation bounds and refusal before writing an out-of-range count; Mac boundary tests pass. Release-test success is reported by the response, not independently rerun here. |
| R4-M1: unsaveable profile states and retained memory | Partial. New profile/add-version checks work; undo can still exceed the file limit. Profile sharing and memory measurements remain outstanding. |
| R4-M2: stale profile results | Partial. Latest-request tokens fix the original race, but a deleted version's index can be reused by another version. |

**Next useful step:** fix the two remaining cases below, retain their regression tests, and run the suite on Mac and Windows at the same final commit. Then proceed with the viewer milestone. Keep custom-profile user testing behind the remaining saveability and memory checks.

## Blockers / Critical Risks

No additional P1 issue was established in this targeted check. The Round 4 save-counter fixes are materially better: carried counts retain their floor, acknowledgement cannot lower the base, and rewinding a revision preserves the counter. The new upper validation bound also prevents a saturated or wrapped counter from being persisted. Saturating arithmetic is acceptable here because the independent file-validation limit rejects exhaustion; saturation alone would not have been enough.

Omitting writer-side counter validation is not a new blocker: the original review offered it as an optional second defence. The shared ordering invariant and cross-platform tests are what must remain correct.

## Moderate Improvements

### R4-M2 remains open — [P2] A deleted version's late profile result changes its replacement

**Code:** [`crates/pe-app/src/session.rs:453`](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/session.rs:453), version deletion; [line 466](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/session.rs:466), request captures a version index; [line 1034](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/session.rs:1034), result checks that index and the previous profile. [`crates/pe-app/src/photo_state.rs:704`](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/photo_state.rs:704) removes the version and shifts the remaining indices.

**Reproduced:** Create two versions with the automatic profile. Start a held profile-file read for version 0. Delete version 0; the remaining version moves into index 0. Release the read. Its token is still current, its stored index still equals 0, and the replacement has the same previous profile. All guards pass, and the deleted version's request changes the replacement's profile.

The original two-file ordering test is fixed, but the version guard identifies a position in a list rather than a stable version identity.

**Fix:** Invalidate pending profile requests when accepted version deletion, addition or switching changes their context. Also invalidate them when a newer explicit profile decision supersedes them. If requests are intentionally retained across version changes, identify their target with a stable version identity instead of its current array index. Keep unrelated rotations unaffected.

**Regression:** `response_probe_deleted_version_does_not_receive_an_old_profile`. Its failure explicitly observed the wrong surviving version receiving the custom profile. The existing helper uses a 300 ms completion window; use a deterministic completion checkpoint for permanent CI coverage, rather than relying solely on elapsed time.

### R4-M1 remains open — [P2] Undo can restore an unsaveable document

**Code:** [`crates/pe-app/src/photo_state.rs:637`](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/photo_state.rs:637), `undo`, and [line 645](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/photo_state.rs:645), `redo`; compare the size checks at [`crates/pe-app/src/session.rs:439`](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/session.rs:439) and [line 1053](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/session.rs:1053).

**Reproduced:** Version 0 previously used a 1 MiB profile, then switched back to automatic. Eleven other versions receive that profile through the new guarded selection path, and each save succeeds. Return to version 0 and undo its profile change. This restores the twelfth embedded copy, exceeds the 16 MiB JSON limit, and makes saving fail with “The edits are too large to save.”

This is the gap the response already acknowledges. Retaining the failed save and warning before close protects against silent loss, but does not make the working state saveable.

**Fix:** Apply saveability validation to proposed undo/redo states before committing their history cursor, with a recoverable refusal that leaves the current state intact. Audit other actions that can increase stored size against the same invariant. Alternatively, deduplicated storage must make these combinations fit within a defined total budget.

**Regression:** `response_probe_undo_does_not_create_an_unsaveable_state`. Both this test and the deletion test failed in the isolated copy after the unchanged suite had passed.

Memory sharing also remains relevant to the 8 GB target. Sharing immutable profile data between history states can be implemented separately from an on-disk format migration; it need not wait for the serialization redesign. Record retained memory under repeated edits before custom-profile user testing.

## What Looks Good

- The engineers first reproduced the supplied failures, then added coverage for repeated reloads, existing sidecars, fallback handover and counter exhaustion. These are meaningful tests of behavior.
- Changing tests to expect a safe refusal is appropriate. The original review explicitly allowed that; the new profile tests verify that subsequent saves still work.
- `fits_in_file` uses the real JSON serializer with a bounded counting writer, avoiding another retained serialized buffer during the size check.
- The response explicitly identifies deferred work and the missing Windows run. Preserve that distinction in the overall closure status: both counter findings are addressed on Mac, while both profile findings are partly addressed.

### Engineer handoff

The accompanying `PhotoEditor-round-4-follow-up-tests.rs` is an **append-only fragment**, not a replacement for the existing test file. Append it to `crates/pe-app/tests/review_regressions.rs` at commit `f59faab`, where it uses the existing helpers, then run:

```sh
cargo test -p pe-app --test review_regressions response_probe -- --test-threads=1
```

Both added tests currently fail. Adapt the undo test to the chosen safe refusal API when fixing it. The accompanying logs distinguish the passing 316-test suite from the two failing follow-up probes. No production changes have been made by this verification.
