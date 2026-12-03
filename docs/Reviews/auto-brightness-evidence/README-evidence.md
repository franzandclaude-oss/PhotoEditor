# Auto brightness review — evidence and reproduction

Review date: 3 December 2026.

Reviewed commit: `e2cce2996578929b4126c9b58dd41246ea3a0c9d` in `franzandclaude-oss/PhotoEditor`.

This bundle contains the engineer response, the isolated diagnostic, its dependency lock, exact output, source archive identity and sample hashes. It contains no sample photographs or full source archive. No application code was changed.

## Reproduce

Arrange a working directory with the supplied `probe/` and a sibling `snapshot/` pointing to a full checkout of the reviewed commit. The three dependencies in `probe/Cargo.toml` refer to `../snapshot/crates/...`. An existing checkout may be used if it is at that exact commit; alternatively adjust these three paths. The source must include the repository's bundled ICC profile assets.

Verify the checkout identity:

```sh
git -C snapshot rev-parse HEAD
```

Run from that working directory, replacing the scan paths with the supplied raw TIFF locations:

```sh
cargo run --offline --locked --release --manifest-path probe/Cargo.toml -- \
  '/absolute/path/to/64_Bit_HDRi_RAW BlackandWhite.tif' \
  '/absolute/path/to/ColourCompare_Raw_FullFrame_II.tif' \
  '/absolute/path/to/ColourCompare_Raw_FullFrame.tif' \
  > reproduced-probe-results.tsv
```

Offline mode assumes dependencies are already cached. Omit `--offline` if they need to be fetched. The review used the pinned repository's Rust dependencies and native colour-management build on the Mac. Compare the printed bases/endpoints, counts and output with `probe-results.tsv`.

## Measurement definition

- Real scan loading, identity scanner linearisation, automatic conversion with `Start`, no roll base, alignment enabled.
- Native-resolution fixed grid, stride eight pixels per axis, central 96% per axis; this is not quarter-size averaging or the benchmark's aligned overlap.
- Normal engine `Develop` conversion and sRGB/Gray Gamma 2.2 output transform.
- Exposure values 0, +0.7, +1.0, +1.1 and +1.2; all other returned settings unchanged.
- White counts mean output values at 1.0 after output transformation/clamping and before integer quantisation. Any-channel white is distinct from all-channel white. Black counts use the analogous output value 0.
- Mean L* is computed from the rendered output; it is not a difference against SilverFast.

The supplemental JSON also records native-grid endpoint counts for the SilverFast positives. Those grids are **not aligned with the raw grids**, and the references are 8-bit. Do not treat those descriptive figures as a matched clipping comparison. They were not used to claim a numerical improvement or degradation against SilverFast in the response.

`sample-manifest.json` identifies the extracted TIFF inputs. `identity.json` pins the GitHub source archive and commit. `evidence-manifest.json` records hashes of the diagnostic inputs and result files in this bundle. The private source archive and the photographs remain outside the handoff.
