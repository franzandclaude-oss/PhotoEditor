#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_color::IccProfile;
use pe_engine::{InputProfileChoice, TileId};
use pe_testkit::Chan;

#[test]
fn fallback_profile_used_during_open_is_also_used_by_the_renderer() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    let mut edits = edits_for(&scan, 0);
    edits.versions[0].doc.input_profile = InputProfileChoice::Srgb;
    store_beside(&scan, &edits);
    // A new greyscale scan replaces an earlier RGB scan at the same path.
    // The old profile was valid when the sidecar was written.
    w.scan_in(&w.scans(), "frame.tif", 700, 500, Chan::Gray);
    w.open(&scan);
    let view = w.session.view();
    let photo = view.photo.unwrap();
    let result = photo.renderer.display_tile(
        photo.state.doc(),
        TileId {
            level: 0,
            tx: 0,
            ty: 0,
        },
        &IccProfile::srgb(),
    );
    assert!(
        result.is_ok(),
        "Open succeeded using a fallback profile but rendering still fails: {result:?}"
    );
}

// ---- Added with the R5-M2 fix: the fallback is used everywhere the stored
// profile would be, it is explained, and it is never written unasked.

use pe_app::photo_state::Resolution;
use pe_app::session::{Action, Banner};
use std::fs;

fn tile_ok(w: &World) -> bool {
    let view = w.session.view();
    let photo = view.photo.unwrap();
    photo
        .renderer
        .display_tile(
            photo.state.doc(),
            TileId {
                level: 0,
                tx: 0,
                ty: 0,
            },
            &IccProfile::srgb(),
        )
        .is_ok()
}

/// A scan whose stored edits name `stored`, then replaced by one of the
/// other kind (`now`) at the same path.
fn replaced(w: &World, stored: InputProfileChoice, was: Chan, now: Chan) -> std::path::PathBuf {
    let scan = w.scan_in(&w.scans(), "frame.tif", 700, 500, was);
    let mut edits = edits_for(&scan, 0);
    edits.versions[0].doc.input_profile = stored;
    store_beside(&scan, &edits);
    w.scan_in(&w.scans(), "frame.tif", 700, 500, now)
}

#[test]
fn fallback_is_explained_and_opening_writes_nothing() {
    let mut w = World::new();
    let scan = replaced(&w, InputProfileChoice::Srgb, Chan::Rgb, Chan::Gray);
    let before = fs::read(pe_sidecar::sidecar_path(&scan)).unwrap();
    w.open(&scan);
    assert!(
        w.banners().contains(&Banner::StoredProfileUnusable),
        "{:?}",
        w.banners()
    );
    assert_eq!(w.state().doc().input_profile, InputProfileChoice::Srgb);
    w.advance(600);
    w.pump_for(100);
    assert_eq!(fs::read(pe_sidecar::sidecar_path(&scan)).unwrap(), before);
}

#[test]
fn fallback_works_from_grey_to_colour_too() {
    let mut w = World::new();
    let scan = replaced(&w, InputProfileChoice::GrayGamma22, Chan::Gray, Chan::Rgb);
    w.open(&scan);
    assert!(tile_ok(&w));
    assert!(w.banners().contains(&Banner::StoredProfileUnusable));
}

#[test]
fn fallback_is_used_for_saving_and_the_stored_choice_is_kept() {
    let mut w = World::new();
    let scan = replaced(&w, InputProfileChoice::Srgb, Chan::Rgb, Chan::Gray);
    w.open(&scan);
    w.act(Action::Resolve(Resolution::KeepEdits));
    w.rotate();
    w.save();
    let saved = stored(&scan);
    assert_eq!(saved.current_doc().geometry.quarter_turns, 1);
    // The choice is the user's to change: it is not swapped silently.
    assert_eq!(saved.current_doc().input_profile, InputProfileChoice::Srgb);
    // The preview was drawn with the fallback, so it is there.
    assert!(pe_sidecar::load_preview(&pe_sidecar::sidecar_path(&scan)).is_some());
    assert!(tile_ok(&w));
}

#[test]
fn fallback_ends_once_a_usable_profile_is_chosen() {
    let mut w = World::new();
    let scan = replaced(&w, InputProfileChoice::Srgb, Chan::Rgb, Chan::Gray);
    w.open(&scan);
    w.act(Action::Resolve(Resolution::KeepEdits));
    w.act(Action::Edit(Box::new(|doc| {
        doc.input_profile = InputProfileChoice::GrayGamma22;
    })));
    w.pump();
    assert!(!w.banners().contains(&Banner::StoredProfileUnusable));
    assert!(tile_ok(&w));
}

#[test]
fn fallback_with_a_read_only_edits_file_writes_nothing_and_keeps_the_export_gate() {
    let mut w = World::new();
    let scan = replaced(&w, InputProfileChoice::Srgb, Chan::Rgb, Chan::Gray);
    let path = pe_sidecar::sidecar_path(&scan);
    let before = fs::read(&path).unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions.clone()).unwrap();

    w.open(&scan);
    assert!(tile_ok(&w));
    assert!(w.banners().contains(&Banner::StoredProfileUnusable));
    // The scan was replaced: the edits are in doubt, and export waits for
    // the user's answer whatever profile is being shown.
    assert!(w.session.may_export().is_err());
    w.advance(600);
    w.pump_for(100);
    assert_eq!(fs::read(&path).unwrap(), before);

    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&path, permissions).unwrap();
}
