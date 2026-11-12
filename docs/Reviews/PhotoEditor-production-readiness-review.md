# PhotoEditor — Production-Readiness Review

**Review date:** 12 November 2026  
**Audience:** Engineering team  
**Scope:** Correctness and edge cases, security, and performance  
**Assessment basis:** Supplied design documents and stage 1 implementation plan; no implementation was provided.

Source references below use the following names and the line numbers in the supplied copies:

| Reference | Document |
|---|---|
| Foundation plan | `2026-11-11-stage-1-foundation.md` |
| Design | `2026-11-11-photo-editor-design.md` |
| README | `README.md` |

Component and function names refer to proposed interfaces. Findings describe design risks, not confirmed defects in running software. **P1** means a high-priority risk that must be resolved before production use.

## Executive Summary

**Production-readiness score: 3/10 — architecture review only.**

The supplied README, lines 7–8, states that no code exists yet. The materials describe a Rust desktop application using egui/wgpu, CPU worker queues, LittleCMS, TIFF files, and ZIP-based edit sidecars. No implementation, dependency lockfile, test results, or benchmarks were supplied.

The architecture is credible, particularly its shared rendering pipeline and memory-conscious processing. However, the proposed contracts leave significant risks around edit persistence, temporary files, profile reloads, and memory exhaustion. **Revise these contracts before implementing the affected components.**

The relevant security boundaries are untrusted TIFF/ICC/ZIP/JPEG input and filesystem writes. This assessment does not establish the security or production behavior of an implementation that was not supplied.

## Blockers / Critical Risks

### B1. [P1] Autosave lacks the identity and ordering needed to prevent lost edits

**Location:** `pe-app` worker/autosave contracts; Foundation plan, lines 847–851.

`Done::SidecarSaved` carries only a result, without a photo identifier or document revision. Saves run on a worker pool, but no per-sidecar serialization is specified. Consequently, an older save could finish after a newer save, or its completion could incorrectly mark newer edits as saved. “Flushed on window close” also needs an explicit completion barrier.

**Concrete fix:** Use one ordered writer per sidecar and include photo identity, destination, and revision in requests and completions. Clear `dirty` only when the acknowledged revision matches the current revision. Retain pending state through photo switches and wait for successful persistence before closing.

**Verification:** Deliberately reverse save completion order, edit during a save, switch photos during a save, and close immediately after editing.

### B2. [P1] Saving after recovery can destroy the only good backup

**Location:** `pe-sidecar::load` and `save`; Foundation plan, lines 663–669.

Consider a corrupt main sidecar and a valid `.bak`. Loading returns the backup’s contents. The next save then copies the corrupt main over `.bak` before replacing the main. If that final replacement fails, cleanup deletes the new temporary file, leaving both persistent copies corrupt.

The assertion that every failed replacement leaves the current filename untouched is also too strong for the proposed Windows API: `ReplaceFileW` documents failures where the replaced file has already moved. See [Microsoft’s ReplaceFileW documentation](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew).

**Concrete fix:** Track which copy was validated, preserve that copy throughout recovery and saving, and never promote an invalid main into the backup. Handle platform replacement failures according to their actual resulting file state.

**Verification:** Inject failure after every save step, particularly the first save following backup recovery.

### B3. [P1] Fixed temporary filenames allow collisions and unsafe cleanup

**Location:** `pe-engine::export`; Foundation plan, lines 605–606. The sidecar temporary-file protocol at lines 664–668 needs equivalent ownership protections.

Two exports to the same destination share `<dest>.part`. They can overwrite each other’s work, and cancelling one can delete the other’s temporary file. An unrelated pre-existing `.part` file is similarly exposed.

The file-identity check is valuable, but checking a path before subsequently opening it leaves a check/open race.

**Concrete fix:** Create a unique temporary file atomically with exclusive creation, retain its handle, and delete only files owned by that operation. Rust’s [`OpenOptions::create_new`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new) supplies the relevant atomic creation guarantee. Serialize final commits to the same destination and explicitly define replacement behavior for existing exports. Apply equivalent ownership rules to sidecar temporary files.

**Verification:** Concurrent exports, cancellation, existing temporary files, and temporary paths that alias another file.

### B4. [P1] Changing the input profile can reload the old document and discard the change

**Location:** Open sequence and `PhotoState` reload; Foundation plan, lines 345, 847–851.

Profile changes trigger a reload through the normal open sequence, which reads the sidecar again. Autosave is delayed by 500 ms, and no save barrier or transfer of the current in-memory document is specified for this reload.

On a fresh scan, changing the input profile can therefore immediately reopen the default document because no sidecar exists yet. Existing unsaved rotation or version changes are exposed too.

**Concrete fix:** Separate initial opening from rebuilding profile-dependent image data. Rebuild using an immutable snapshot of the current document, preserving histories, dirty state, and selected version. Accept the rebuilt result only if its document revision remains current.

**Verification:** Change a profile before the first autosave and switch between versions that use different profiles.

### B5. [P1] Input limits do not yet prevent malformed files from exhausting memory

**Location:** TIFF limits at Foundation plan, line 199; raster loading at lines 317–344; sidecar loading and invariants at lines 639–669.

The TIFF library limits individual decoding buffers and tag values; they are not an application-wide allocation budget. The proposed native raster allocation, pyramids, ZIP contents, and preview JPEG decoding need their own limits. A small malformed file declaring enormous dimensions can trigger allocation before the reader reaches its truncated pixel data. See the TIFF library’s [limit definitions](https://docs.rs/tiff/latest/tiff/decoder/struct.Limits.html).

Sidecars also need semantic validation: derived JSON deserialization alone does not enforce non-empty versions, a valid `current` index, or valid geometry.

**Concrete fix:** Validate dimensions and checked size arithmetic before allocation; cap total decoded bytes, metadata, page counts, and ZIP/JPEG payloads; enforce sidecar invariants before exposing a `Sidecar`. Bound custom decoding paths as carefully as library paths.

**Verification:** Huge dimensions with tiny payloads, oversized compressed sidecars, invalid version indices, and excessive page chains.

### B6. [P1] Discarding stale results does not bound background memory or computation

**Location:** Worker ownership and viewer scheduling; Foundation plan, lines 714, 733–734, 773–774.

Queued tile jobs retain `Arc<Renderer>`, which retains the scan. Rapid photo switching can therefore retain several large images even after clearing the LRU. Stale jobs can also repopulate the cache. The eight-upload-per-frame limit controls GPU uploads, but does not bound completed tiles waiting in memory.

**Concrete fix:** Bound job queues and completion bytes, deduplicate in-flight tile requests, cancel obsolete work before execution, and limit concurrent loads. Account for retained scans and temporary buffers within a process-wide budget.

**Verification:** Repeatedly switch large photos while panning and cancelling loads; measure peak memory and current-view latency.

## Moderate Improvements

### M1. Sampled fingerprints cannot reliably detect changed scans

**Location:** `fingerprint`; Foundation plan, lines 343–356.

Changing bytes in the middle of a large file leaves the fingerprint unchanged when its length and dimensions remain constant. That can incorrectly reuse sidecars or cached pixels.

**Recommended change:** Use the sampled fingerprint for candidate lookup, then verify a full-content digest before attaching edits. Ensure metadata, hashing, and decoding refer to the same file snapshot.

### M2. Pixel-aligned tile rectangles do not guarantee seamless filtering

**Location:** Tiled viewer; Foundation plan, lines 707–708 and 773.

Linear filtering at a texture boundary needs neighboring image samples. Separate textures containing only their own tile pixels cannot supply those samples; snapping rectangles together addresses geometric gaps only.

**Recommended change:** Add neighboring-pixel gutters and appropriate texture coordinates. Compare tiled rendering against a continuous-image reference at fractional zooms, across boundaries and partial edge tiles.

### M3. The relaxed colour tolerance exempts more than near-black channels

**Location:** Colour tests; Foundation plan, lines 284, 291–292, and 613.

The export test allows ±64 for **all channels of a pixel** whenever any channel is below 514. This can hide errors in its bright channels. Near-black floating-point sensitivity is plausible, but the supplied materials do not establish the chosen ±64 bound.

**Recommended change:** Apply tolerances per channel and measure errors using the actual committed profiles and transform settings. Also add a genuinely out-of-range working-space fixture: Adobe RGB red surviving conversion does not by itself prove that negative or above-one working values remain unclipped.

### M4. Display-profile discovery exposes synchronous file I/O to the frame loop

**Location:** `display_profile(frame)`; Foundation plan, lines 796–801.

The synchronous function returns a parsed profile, reads profile-file bytes on Windows, and is re-queried once a second. Its straightforward implementation conflicts with the requirement that the UI thread never performs file I/O and can introduce periodic stalls.

**Recommended change:** Return the cached profile immediately. Perform file reading and profile parsing asynchronously, publishing a new generation when the result changes.

### M5. Healing invalidation must include source dependencies

**Location:** Later-stage healing architecture; Design, lines 158–160. Resolve before stage 4.

Re-baking only later heals whose destination overlaps an earlier changed heal is insufficient. A later clone can read pixels from that earlier heal while writing somewhere entirely different. Its destination does not overlap, but its baked result is now stale.

**Recommended change:** Track each operation’s read footprint—including source patches, blending neighborhoods, and grain samples—and invalidate dependents transitively.

## What Looks Good

- **Engine/UI separation and one CPU pipeline are strong choices.** They support headless verification and reduce preview/export divergence. References: Design, lines 59–76.
- **Native-depth storage and streaming export fit the constrained laptop.** The direct seek path for large uncompressed strips is particularly appropriate. References: Foundation plan, lines 224, 340–344, and 490–492.
- **The revised LittleCMS threading approach is sound.** Byte-backed profiles and context-created transforms with `NO_CACHE` align with the documented `Send`/`Sync` model. Reference: Foundation plan, line 280; [LittleCMS wrapper documentation](https://docs.rs/lcms2/latest/lcms2/struct.Transform.html).
- **The revised dithering rule is mathematically reasonable.** Position-based noise avoids band boundaries, shared channel noise preserves neutral greys, and the open ±0.5 interval preserves exact quantization levels. Reference: Foundation plan, line 283.
- **The planned verification has useful independent evidence.** A TIFF fixture from another writer, early real-scan checks, cross-platform golden renders, and memory measurement inside the actual application are appropriate checks. References: Foundation plan, lines 144, 370–372, 968, and 984.
