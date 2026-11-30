//! The engine's foundations: pixel buffers at native depth, the pyramid of
//! reduced levels, loading a scan, its fingerprint, and the memory ledger
//! that every whole-image buffer in the process is counted by; and the edit
//! document, with the film setup, input profile, rotation and tone settings
//! it records, and the rules every tone keeps; and the renderer, which
//! turns a scan and a document into finished 8-bit tiles on the CPU, with
//! the cache of working-space tiles behind it.
//!
//! No whole-image buffer is allocated before the ledger ([`ScanMemory`]) has
//! granted its bytes, and the bytes go back only when the buffer is dropped.
//! Buffers are shared (`Arc`), never copied, between the open photo, a
//! rebuild of the reduced levels and an export.

mod bounded;
mod cache;
mod classify;
mod convert;
mod develop;
mod doc;
mod error;
mod export;
mod fingerprint;
mod geometry;
mod histogram;
mod history;
mod input_profile;
mod install;
mod linearize;
mod memory;
mod pyramid;
mod raster;
mod render;
mod resize;
mod scan;
mod source;
mod tone;

pub use bounded::bounded;
pub use cache::{CacheKey, SCANNER_LINEAR, TILE, TileCache, TileId, cache_budget};
pub use classify::{classify, has_raw_negative_markers, is_recognised_linear_raw};
pub use convert::{
    AUTO_SHORT_SIDE, AutoMode, AutoResult, BALANCE_DENSITY, BASE_MIN, BRIGHT_MAX_SHARE, BaseFrom,
    CLEARER_SHARE, Conversion, ConversionError, ConversionPlan, ConversionTrace, DENSITY_MAX,
    EDGE_LINES, EDGE_RUN, EDGE_STEP, FLARE_STEP, FLAT_SHARE, HEADROOM, HOLDER_BLUR, LINE_BIN,
    MIN_PIXELS, MIN_SAMPLED, MIN_SPAN, OPAQUE_MAX_SHARE, OPAQUE_STEP, RANGE, REACH_SLACK,
    REBATE_BAND, RECIPE, Rect, U_MAX, U_MIN, V_FLOOR, auto_level, auto_line_stats_bytes,
    reference_channel,
};
pub use develop::Develop;
pub use doc::{EditDoc, FilmKind, FilmSetup, InputProfileChoice, ScanType};
pub use error::EngineError;
pub use export::{
    Destination, DestinationNow, ExportFormat, ExportHooks, ExportSize, ExportSpec, OutputProfile,
    ResolvedExport, can_keep_old, check_export, destination_now, export, export_hooked,
    output_pixels, resolve_export, resolve_output_profile, validate_spec,
};
pub use fingerprint::Fingerprint;
pub use geometry::{Geometry, MIN_TRIM_SIDE, Placed, Trim, TrimError};
pub use histogram::{CLIP_MARGIN, Clipped, Histogram, Histograms, bin_of, clipped, plain_bin};
pub use history::History;
pub use input_profile::{Notice, resolve_effective_input_profile, resolve_input_profile};
pub use install::{Left, NotPlaced, copy_into_new, copy_reader_into_new, move_no_replace};
pub use linearize::Linearizer;
pub use memory::{Reservation, ScanMemory, scan_budget};
pub use pyramid::{Reduced, build_reduced, level_dims, reduced_bytes_needed, scan_bytes_needed};
pub use raster::{Raster, ch_of, channel_count};
pub use render::{
    DisplayTile, GUTTER, LevelAt, Overlay, RenderStats, Renderer, SampleProducts, ScreenPath,
    render_preview,
};
pub use resize::Resizer;
pub use scan::{
    LoadHooks, Progress, Scan, level_for, load_scan, load_scan_hooked, peek_meta, quick_preview,
    quick_preview_from,
};
pub use source::{
    ScanHeader, SourceFile, SourceStamp, hash_source, hash_source_hooked,
    open_to_rewrite_without_following, open_without_waiting, open_without_waiting_or_following,
};
pub use tone::colour;
pub use tone::encode;
pub use tone::{
    Balance, BwMix, Curve, Curves, Levels, LevelsChannel, MAX_CURVE_POINTS, Saturation,
    SaturationPlan, Spline, Tint, Tone, ToneError, ToneStage, ToneTrace, Toning, ToningPlan,
    balance_gains, bw_mix, bw_weights, hue_colour, levels, levels_f64, reference_levels_curves,
    reference_tone, saturate, srgb_hue, tone_grey,
};
