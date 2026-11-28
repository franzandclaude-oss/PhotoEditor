#![allow(clippy::unwrap_used)]
mod common;
use common::World;
use pe_app::debug::FrameRate;
use pe_app::display_profile::{ProfileSource, read_display_profile};
use pe_color::IccProfile;
use pe_engine::TileId;
use std::time::{Duration, Instant};

#[test]
fn display_profile_falls_back_when_parsed_profile_cannot_draw_rgb_tiles() {
    let mut w = World::new();
    let path = w.scan("frame.tif", 700, 500);
    w.open(&path);
    // This is parseable ICC data, but it cannot be an RGB display target.
    let display = read_display_profile(ProfileSource::Bytes(
        IccProfile::gray_gamma22().bytes().to_vec(),
    ));
    let view = w.session.view();
    let photo = view.photo.unwrap();
    let result = photo.renderer.display_tile(
        photo.state.doc(),
        TileId {
            level: 0,
            tx: 0,
            ty: 0,
        },
        &display.profile,
    );
    assert!(
        result.is_ok(),
        "A parseable but unusable screen profile bypassed the sRGB fallback: {result:?}"
    );
}

#[test]
fn frame_gap_readout_reports_a_stall_longer_than_its_one_second_window() {
    let mut frames = FrameRate::default();
    let start = Instant::now();
    frames.tick(start);
    let after_stall = start + Duration::from_millis(1500);
    frames.tick(after_stall);
    assert_eq!(
        frames.longest_gap(after_stall),
        Duration::from_millis(1500),
        "The readout hid the stall that ended on the frame just drawn"
    );
}
