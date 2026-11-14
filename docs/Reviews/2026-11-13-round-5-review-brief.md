# PhotoEditor: independent implementation review, round 5 (brief)

**Snapshot:** `PhotoEditor-stage-1-foundation.zip`. The archive comment gives the commit, `e2d902d`, on branch `stage-1-foundation`.
**Previous round:** round 4 reviewed commit `33dd111`. Your report and our response are both in the zip, under `docs/Reviews/`.

## What to review

These parts have **not yet had an independent review**:

1. **Task 5, colour:** `crates/pe-color` (transforms, precision, quantise/dither, profiles).
2. **Task 6 and 6b, scan loading:** `crates/pe-engine/src/` `scan.rs`, `source.rs`, `input_profile.rs`, `linearize.rs`, `pyramid.rs`, `memory.rs` (the memory ledger), `fingerprint.rs` and `classify.rs`, together with their tests. In round 3, an independent read of Tasks 3 and 4 found six real issues. An in-house read of Tasks 5 and 6 found nothing (handover decision 15).
3. **Task 14, the non-visual part:** `crates/pe-app/src/` `session.rs`, `photo_state.rs`, `save_queue.rs`, `autosave.rs`, `disk_writer.rs` and `worker.rs`, plus the end-to-end tests in `crates/pe-app/tests/`. Round 4 looked at parts of these. Please review them as a whole, and pay particular attention to everything that changed after `33dd111`.
4. **Changes since round 4:**
   - the fixes for R4-B1, R4-B2, R4-M1 and R4-M2, and the follow-ups to them (commits `f59faab`, `1f94e57`, `8109070`, `bf81391`);
   - the autosave fix (`6342870`, handover decision 18);
   - **sidecar format 2** (`6e5bcdb`, decision 19): each profile is stored once per file, and format 1 is migrated (`crates/pe-sidecar/src/migrate.rs`, `format.rs`).

## Where to read first

- `docs/superpowers/plans/2026-11-12-handover.md`: the current state, and decisions 1 to 19 (the places where the build departs from the plan).
- `docs/Reviews/2026-11-13-response-to-round-4-review.md`: what was changed for each round 4 finding, and what was deliberately not done.
- `docs/superpowers/plans/2026-11-11-stage-1-foundation.md`: the plan for each task.
- `docs/superpowers/plans/2026-11-11-stage-1-results.md`: the gate results and measurements.

## Out of scope

- **The window and viewer (Task 13b), panels, the TIFF writer and the full export flow.** These have not been built yet.
- **The Task 1b on-screen colour check.** The Mac result is recorded. The Windows half is being run separately.
- `samples/` (real scans) is not included, so the tests that need it skip.

## What we'd like back

- The same format as round 4: a score, a decision, and findings with an ID, severity, location, cause and a reproducing sequence where possible.
- Regression tests for confirmed findings, in a separate file, as last time.
- Your view on whether the headless foundation can now be signed off, and the viewer (Task 13b) started.

## Checks

- `cargo test --workspace`: **327 passed, 0 failed, 2 ignored** on macOS (run 13 November). Windows CI is green at this commit (325 pass there; two sidecar tests are macOS only).
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo deny check licenses`.
