//! The histogram reaching the open photo (Task 10): a late reply never
//! lands on the wrong photo, version or document.
#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::session::Action;
use pe_app::worker::{Job, PhotoId};
use pe_engine::{EditDoc, Renderer};
use std::sync::{Arc, Weak};

/// The open photo's id, version, document and renderer.
fn open_photo(w: &World) -> (PhotoId, usize, Arc<EditDoc>, Weak<Renderer>) {
    let view = w.session.view();
    let photo = view.photo.unwrap();
    (
        photo.state.photo,
        photo.state.current_version(),
        Arc::clone(photo.state.doc()),
        Arc::downgrade(photo.renderer),
    )
}

/// Asks the worker for a histogram as given and waits for the session to
/// have taken in its reply, used or not.
fn ask(w: &mut World, photo: PhotoId, version: usize, doc: Arc<EditDoc>, renderer: Weak<Renderer>) {
    let before = w.session.histogram_results();
    w.session.worker().submit(Job::Histogram {
        photo,
        version,
        doc,
        renderer,
        level: 0,
    });
    w.settle("the histogram's reply", |w| {
        w.session.histogram_results() > before
    });
}

fn shown_pixels(w: &World) -> Option<u64> {
    let view = w.session.view();
    view.photo
        .and_then(|p| p.histogram.map(|shown| shown.histogram.pixels))
}

#[test]
fn a_histogram_for_another_photo_is_dropped() {
    let mut w = World::new();
    let first = w.scan("first.tif", 600, 400);
    w.open(&first);
    let (photo, version, doc, renderer) = open_photo(&w);

    // Another photo's, another version's: dropped.
    ask(
        &mut w,
        photo + 1,
        version,
        Arc::clone(&doc),
        renderer.clone(),
    );
    assert_eq!(shown_pixels(&w), None);
    ask(
        &mut w,
        photo,
        version + 1,
        Arc::clone(&doc),
        renderer.clone(),
    );
    assert_eq!(shown_pixels(&w), None);

    // The photo's own: kept, for the Levels panel.
    ask(&mut w, photo, version, Arc::clone(&doc), renderer.clone());
    assert_eq!(shown_pixels(&w), Some(600 * 400));
    {
        let view = w.session.view();
        let shown = view.photo.unwrap().histogram.unwrap();
        assert_eq!(shown.version, version);
        assert!(Arc::ptr_eq(&shown.doc, &doc));
    }

    // An edit later, a reply for the document before it is dropped, and
    // the last one kept stays.
    w.act(Action::Edit(Box::new(|doc| {
        doc.tone.levels.master.gamma = 1.4
    })));
    ask(&mut w, photo, version, Arc::clone(&doc), renderer.clone());
    {
        let view = w.session.view();
        let shown = view.photo.unwrap().histogram.unwrap();
        assert!(Arc::ptr_eq(&shown.doc, &doc), "the older one was not kept");
    }
    let (_, _, edited, _) = open_photo(&w);
    ask(
        &mut w,
        photo,
        version,
        Arc::clone(&edited),
        renderer.clone(),
    );
    {
        let view = w.session.view();
        let shown = view.photo.unwrap().histogram.unwrap();
        assert!(Arc::ptr_eq(&shown.doc, &edited));
    }

    // Another photo opened: the histogram went with the first, and a late
    // reply for the first doesn't land on the second. (Held here, the
    // first photo's renderer can still make one.)
    let held = renderer.upgrade().unwrap();
    let second = w.scan("second.tif", 640, 480);
    w.open(&second);
    assert_eq!(shown_pixels(&w), None);
    let (_, second_version, _, _) = open_photo(&w);
    assert_eq!(second_version, version);
    ask(&mut w, photo, version, edited, Arc::downgrade(&held));
    assert_eq!(shown_pixels(&w), None);
}
