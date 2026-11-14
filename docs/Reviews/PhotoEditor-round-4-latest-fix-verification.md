# PhotoEditor — Verification of the Latest Round 4 Fixes

**Date:** 13 November 2026  
**Commit checked:** `1f94e574aadcddb68df16521e3ce2374bba67af7`  
**Scope:** verify the follow-up changes against the previous Round 4 reports and the updated response. This is not a new full-product readiness score.

## Executive Summary

**The two issues in the previous verification are fixed in the checked Mac scenarios.** The deleted-version profile test passes, and undo now refuses an oversized state without making later saving fail. An additional independent redo test also passes.

I independently ran the unchanged workspace suite in an isolated copy: **318 passed, 0 failed, 2 ignored**. Private sample photographs were omitted, so the real-sample smoke test returns without exercising those files. Windows verification remains outstanding.

**One further case of R4-M2 remains open:** a pending profile-file read can override newer built-in profile choices if the user returns to the profile value that was current when the read started. A focused test reproduces this deterministically using the new completion checkpoint.

**Next step:** invalidate the pending file request when each newer profile decision occurs, add the regression, and run both platforms at the resulting commit. The profile-memory work remains a prerequisite for custom-profile user testing.

## Blockers / Critical Risks

No new P1 issue was established in this targeted verification. The two original save-counter findings remain addressed in the checked code and Mac regressions. The original Windows gate is still pending; these Mac results do not close it.

## Moderate Improvements

### R4-M2 — [P2] Returning to Auto lets an old profile read become current again

**Locations:** [`crates/pe-app/src/session.rs:430`](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/session.rs:430), `Session::act`; [line 442](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/session.rs:442), request invalidation checks version context; [line 1077](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/session.rs:1077), result acceptance compares the profile's value at completion with its original value.

**Reproduction:**

1. Open a scan whose input-profile choice is Auto.
2. Start a profile-file read and hold it at the existing worker hook.
3. Explicitly choose Adobe RGB, then explicitly choose Auto, using the same `Action::Edit` path as the existing built-in-choice test.
4. Release the read and wait for `profile_results()` to confirm its result was processed.
5. The old result changes Auto to the custom profile, overriding the user's last choice.

The token still matches because neither built-in choice invalidates it. Version index/count did not change, and the final Auto value equals the captured original Auto value. Equality of the final values does not prove that no newer decision occurred in between.

**Concrete fix:** Clear the pending profile request, or advance a selection generation, when a newer input-profile decision is made. For the current action model, invalidate it immediately when an accepted edit changes `input_profile`, rather than waiting to compare values when the file finishes. An explicit profile-selection action can also express a newer choice even when it selects the already-current value. Retain the current version-change and undo/discard invalidation. An unrelated rotation must still leave the pending request usable.

**Regression:** `final_probe_built_in_choices_invalidate_an_earlier_file_read` fails at this commit. It uses the new completion checkpoint rather than a fixed sleep. This is a remaining case of the existing M2 finding, not another save-counter problem.

### R4-M1 — Saveability fixes verified; memory work remains open

The supplied undo regression passes with the expected safe refusal. I also added `final_probe_redo_refuses_an_oversized_state_and_saving_continues`: it prepares a redo that would restore a twelfth 1 MiB embedded profile, verifies refusal, verifies that the document, revision and redo availability are preserved, then makes another edit and saves successfully. **That test passes.**

The relevant guards are [`crates/pe-app/src/photo_state.rs:645`](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/photo_state.rs:645), `undo`, and [line 658](/Users/ste.r/Desktop/Claude/PhotoEditor/crates/pe-app/src/photo_state.rs:658), `redo`.

The response correctly leaves immutable profile sharing, deduplicated sidecar storage and retained-memory measurement open. No new memory measurement was made in this check. Track those tasks before custom-profile user testing; the earlier deep-copy cost has not been removed by size refusal.

## What Looks Good

- Accepted version changes now cancel pending profile requests. This fixes the deleted-version/index-reuse case without cancelling the request when an Add version action is refused.
- Oversized undo and redo preserve the current working state and report a refusal. The original undo scenario and the new redo scenario both leave saving operational.
- `Session::profile_results()` gives the tests a real completion checkpoint for discarded results. This is a substantive improvement over the earlier fixed 300 ms wait.
- The updated response records remaining memory work and the outstanding Windows run explicitly.

### Engineer handoff

The accompanying `PhotoEditor-round-4-latest-checks.rs` is an **append-only fragment** for the existing `crates/pe-app/tests/review_regressions.rs` at commit `1f94e57`. It uses that file's imports and helpers. Append it, then run:

```sh
cargo test -p pe-app --test review_regressions final_probe -- --test-threads=1
```

Current result: **one passes (redo), one fails (newer built-in choices)**. The profile-read test needs at least three available logical CPUs, like the existing helper; it ran and failed on this Mac. The package includes separate logs for the unchanged 318-test suite and the two added checks. The original project and production code were not modified.
