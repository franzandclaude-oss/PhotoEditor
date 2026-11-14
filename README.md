# PhotoEditor (working name)

Cross-platform (Mac + Windows) photo editor for film scans (SilverFast / Epson V600 TIFFs, 8- and 16-bit),
replacing Photoshop. Core tools: levels, curves, saturation/vibrance, negative conversion, and invisible healing
of dust, hairs, scratches and Newton rings.

**Status:** stage 1 (foundation) is built on the `stage-1-foundation` branch: opening scans, colour management,
the tiled viewer, film setup, turning, undo, versions, autosave, the thumbnail strip and export. Its final checks on
the Windows laptop and the stage review are still to do. Design: `docs/superpowers/specs/2026-11-11-photo-editor-design.md`;
plan and measured results: `docs/superpowers/plans/` (each with a plain-English `-PLAIN` version where there is one).
Test scans live in `samples/` (gitignored, so not in the repo).

## Running it

Needs Rust (`rustup`, stable); on Windows also the Visual Studio C++ Build Tools.

```text
cargo run --release -p pe-app                       # the app
cargo run --release -p pe-app -- --debug <scan.tif>  # with the frame-rate / open-to-sharp / memory readout
cargo test --workspace                              # all tests (the sample checks skip without samples/)
cargo test --release -p pe-engine --test samples -- --nocapture   # every sample in samples/
cargo test --release -p pe-engine --test golden     # renders must match the committed golden files
cargo run --release -p pe-engine --example open_bench -- <scan.tif> [--export <out.tif>]   # load and export timings
cargo run --release -p pe-engine --example make_hdri_raw -- <out.tif>   # a synthetic 300 MB 120 HDRi RAW
```

Before every commit: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace`, `cargo deny check licenses`. CI runs the same on Windows, only when started by hand.
