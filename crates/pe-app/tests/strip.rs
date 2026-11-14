//! The strip's thumbnails with a real session (plan, Task 15).
#![allow(clippy::unwrap_used)]
mod common;
use common::*;

/// Portrait or landscape, from a thumbnail.
fn upright(thumb: &pe_app::strip::thumbs::Thumb) -> bool {
    match thumb {
        pe_app::strip::thumbs::Thumb::Ready { width, height, .. } => height > width,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_edited_photo_s_thumbnail_shows_the_edit() {
    use pe_app::strip::thumbs::make_thumb;
    let mut w = World::new();
    let scan = w.scan("one.tif", 600, 400);
    let cache = w.dirs().cache;
    let before = make_thumb(&scan, &cache);
    assert!(!upright(&before));

    w.open(&scan);
    w.rotate();
    w.save();
    // The autosave stored the edited look in the edits file, and the
    // thumbnail follows it.
    assert!(upright(&make_thumb(&scan, &cache)));
}
