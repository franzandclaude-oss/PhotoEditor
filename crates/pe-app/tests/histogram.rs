//! The histogram reaching the open photo (Task 10): when the session asks
//! the worker for one (B7), and a late reply never landing on the wrong
//! photo, opening, version or document.
#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::session::{Action, HistogramFor};
use pe_app::worker::{Job, JobKind};
use pe_engine::{InputProfileChoice, Renderer};
use std::sync::{Arc, Weak};

/// What the open photo's histogram at `level` would be of, and its
/// renderer.
fn open_photo(w: &World, level: u8) -> (HistogramFor, Weak<Renderer>) {
    let view = w.session.view();
    let photo = view.photo.unwrap();
    let of = HistogramFor {
        photo: photo.state.photo,
        opening: photo.generation,
        version: photo.state.current_version(),
        doc: Arc::clone(photo.state.doc()),
        level,
    };
    (of, Arc::downgrade(photo.renderer))
}

/// Asks the worker directly for the histogram `of`, as a late reply would
/// come, and waits for the session to have taken in its reply, used or
/// not.
fn ask(w: &mut World, of: &HistogramFor, renderer: Weak<Renderer>) {
    let before = w.session.histogram_results();
    w.session.worker().submit(Job::Histogram {
        photo: of.photo,
        opening: of.opening,
        version: of.version,
        doc: Arc::clone(&of.doc),
        renderer,
        level: of.level,
    });
    w.settle("the histogram's reply", |w| {
        w.session.histogram_results() > before
    });
}

/// What the kept histogram is of, and its pixels.
fn shown(w: &World) -> Option<(HistogramFor, u64)> {
    let view = w.session.view();
    view.photo
        .and_then(|p| p.histogram.map(|h| (h.of.clone(), h.histogram.pixels)))
}

fn shown_is(w: &World, of: &HistogramFor) -> bool {
    shown(w).is_some_and(|(shown, _)| shown.same(of))
}

#[test]
fn a_histogram_for_another_photo_is_dropped() {
    let mut w = World::new();
    let first = w.scan("first.tif", 600, 400);
    w.open(&first);
    let (of, renderer) = open_photo(&w, 0);

    // Another photo's, another version's: dropped.
    let other_photo = HistogramFor {
        photo: of.photo + 1,
        ..of.clone()
    };
    ask(&mut w, &other_photo, renderer.clone());
    assert!(shown(&w).is_none());
    let other_version = HistogramFor {
        version: of.version + 1,
        ..of.clone()
    };
    ask(&mut w, &other_version, renderer.clone());
    assert!(shown(&w).is_none());

    // The photo's own: kept, for the Levels panel, with what it is of.
    ask(&mut w, &of, renderer.clone());
    let (kept, pixels) = shown(&w).unwrap();
    assert!(kept.same(&of));
    assert_eq!((kept.level, pixels), (0, 600 * 400));

    // An edit later, a reply for the document before it is dropped, and
    // the last one kept stays.
    w.act(Action::Edit(Box::new(|doc| {
        doc.tone.levels.master.gamma = 1.4
    })));
    ask(&mut w, &of, renderer.clone());
    assert!(shown_is(&w, &of), "the older one was not kept");
    let (edited, _) = open_photo(&w, 0);
    ask(&mut w, &edited, renderer.clone());
    assert!(shown_is(&w, &edited));

    // The reduced levels rebuilt (another input profile): a reply from
    // before the rebuild, for the document now on screen, is dropped.
    w.act(Action::Edit(Box::new(|doc| {
        doc.input_profile = InputProfileChoice::AdobeRgb;
    })));
    w.settle("the new levels", |w| {
        let view = w.session.view();
        let photo = view.photo.unwrap();
        !photo.rebuilding && photo.generation != of.opening
    });
    let (rebuilt, new_renderer) = open_photo(&w, 0);
    let before_rebuild = HistogramFor {
        opening: of.opening,
        ..rebuilt.clone()
    };
    let held_old = renderer.upgrade();
    ask(
        &mut w,
        &before_rebuild,
        held_old
            .as_ref()
            .map_or_else(|| new_renderer.clone(), Arc::downgrade),
    );
    assert!(
        shown_is(&w, &edited),
        "a reply from before the rebuild landed"
    );
    ask(&mut w, &rebuilt, new_renderer.clone());
    assert!(shown_is(&w, &rebuilt));
    drop(held_old);

    // Another photo opened: the histogram went with the first, and a late
    // reply for the first doesn't land on the second. (Held here, the
    // first photo's renderer can still make one.)
    let held = new_renderer.upgrade().unwrap();
    let second = w.scan("second.tif", 640, 480);
    w.open(&second);
    assert!(shown(&w).is_none());
    let (second_of, _) = open_photo(&w, 0);
    assert_eq!(second_of.version, rebuilt.version);
    ask(&mut w, &rebuilt, Arc::downgrade(&held));
    assert!(shown(&w).is_none());
}

/// The histogram is keyed by the document and the fit level, not by the
/// viewer's generation (B7): zooming and panning draw the same document
/// again, and want its histogram again, but the worker is asked once,
/// whether the reply is still to come or has been kept.
#[test]
fn zooming_does_not_redo_the_histogram() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 1100, 700);
    w.open(&scan);
    let (of, _) = open_photo(&w, 1);
    let asked = |w: &World| w.jobs.count(JobKind::Histogram);

    w.jobs.hold(JobKind::Histogram);
    w.session.want_histogram(of.clone());
    w.settle("the histogram to start", |w| asked(w) == 1);
    // Zoomed while it is being made.
    w.session.want_histogram(of.clone());
    w.jobs.release(JobKind::Histogram);
    w.settle("the histogram", |w| shown_is(w, &of));
    // Zoomed and panned after it came.
    w.session.want_histogram(of.clone());
    w.session.want_histogram(of.clone());
    w.pump_for(50);
    assert_eq!(asked(&w), 1);

    // The window made smaller, so the fit view is at another level: asked
    // again.
    let smaller = HistogramFor {
        level: 2,
        ..of.clone()
    };
    w.session.want_histogram(smaller.clone());
    w.settle("the histogram at the new level", |w| shown_is(w, &smaller));
    assert_eq!(asked(&w), 2);
}

/// A document come back to by an undo is asked for again when its
/// histogram was never kept: asked for, its reply dropped because the
/// document had moved on, and the next document undone before its tiles
/// all arrived.
#[test]
fn an_undo_back_to_a_document_asks_for_it_again() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 600, 400);
    w.open(&scan);
    let (a, _) = open_photo(&w, 0);
    let asked = |w: &World| w.jobs.count(JobKind::Histogram);

    w.jobs.hold(JobKind::Histogram);
    w.session.want_histogram(a.clone());
    w.settle("the histogram to start", |w| asked(w) == 1);
    // The document moves on before A's reply comes, and A's is dropped.
    w.act(Action::Edit(Box::new(|doc| {
        doc.tone.levels.master.gamma = 1.4
    })));
    let replies = w.session.histogram_results();
    w.jobs.release(JobKind::Histogram);
    w.settle("A's reply", |w| w.session.histogram_results() > replies);
    assert!(shown(&w).is_none());

    // Undone before B's tiles all arrived (so B was never wanted): A again.
    w.act(Action::Undo);
    let (back, _) = open_photo(&w, 0);
    assert!(back.same(&a), "the undo gave another document");
    w.session.want_histogram(back);
    w.settle("A's histogram", |w| shown_is(w, &a));
    assert_eq!(asked(&w), 2);
}

/// What the panel draws (Task 11): the kept histogram, at full strength
/// while it is of the document, version, opening and photo on screen, and
/// dimmed (the last one for this photo and version) after an edit until
/// the new one comes. Never one of another version.
#[test]
fn a_histogram_is_dimmed_when_stale_and_never_of_another_version() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 600, 400);
    w.open(&scan);
    // The pixel count and whether it is current; none if nothing is drawn.
    let shown = |w: &World| {
        let view = w.session.view();
        view.photo
            .unwrap()
            .shown_histogram()
            .map(|now| (now.histogram.pixels, now.current))
    };
    assert_eq!(shown(&w), None, "nothing is kept yet");

    let (a, renderer) = open_photo(&w, 0);
    ask(&mut w, &a, renderer.clone());
    assert_eq!(shown(&w), Some((600 * 400, true)));

    // An edit: the one kept is still drawn, but it is not current.
    w.act(Action::Edit(Box::new(|doc| {
        doc.tone.levels.master.gamma = 1.4
    })));
    assert!(shown_is(&w, &a), "still kept");
    assert_eq!(shown(&w), Some((600 * 400, false)), "stale: dimmed");
    let (b, _) = open_photo(&w, 0);
    ask(&mut w, &b, renderer.clone());
    assert_eq!(shown(&w), Some((600 * 400, true)), "the new one is current");

    // Back to the first document by an undo: the second's is stale for it.
    w.act(Action::Undo);
    assert_eq!(shown(&w), Some((600 * 400, false)));
    w.act(Action::Redo);
    assert_eq!(
        shown(&w),
        Some((600 * 400, true)),
        "and redone to the second"
    );

    // Another version of the photo: never the other version's histogram.
    w.act(Action::AddVersion("Two".into()));
    assert_eq!(shown(&w), None);
    w.act(Action::SwitchVersion(0));
    assert_eq!(shown(&w), Some((600 * 400, true)), "and back to its own");
}

/// The Levels panel's graph (Ste, 17 November, open item C10): the picture
/// going into Levels, as Photoshop shows it. Levels doesn't change it, so a
/// Levels edit (or Curves, or saturation) leaves it drawn at full strength
/// and unchanged while the picture's histogram above is dimmed until its
/// new one comes; balance comes before Levels and dims both.
#[test]
fn the_levels_graph_stays_current_through_a_levels_edit() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 600, 400);
    w.open(&scan);
    // Whether the picture's histogram is current, and the Levels graph
    // with whether it is.
    let both = |w: &World| {
        let view = w.session.view();
        let photo = view.photo.unwrap();
        (
            photo.shown_histogram().map(|now| now.current),
            photo
                .shown_levels_histogram()
                .map(|now| (now.histogram.clone(), now.current)),
        )
    };
    assert_eq!(both(&w), (None, None), "nothing is kept yet");

    let (a, renderer) = open_photo(&w, 0);
    ask(&mut w, &a, renderer.clone());
    let (picture, levels) = both(&w);
    assert_eq!(picture, Some(true));
    let (graph, current) = levels.unwrap();
    assert!(current);
    assert_eq!(graph.pixels, 600 * 400);

    // Levels, Curves and saturation edited: the picture's histogram is
    // stale, the Levels graph isn't, and is the same graph.
    for edit in [
        Box::new(|doc: &mut pe_engine::EditDoc| doc.tone.levels.master.gamma = 1.4)
            as Box<dyn Fn(&mut pe_engine::EditDoc) + Send>,
        Box::new(|doc: &mut pe_engine::EditDoc| doc.tone.levels.red.in_white = 0.6),
        Box::new(|doc: &mut pe_engine::EditDoc| {
            doc.tone.curves.master.points = vec![[0.0, 0.1], [1.0, 1.0]]
        }),
        Box::new(|doc: &mut pe_engine::EditDoc| doc.tone.saturation.saturation = 30.0),
    ] {
        w.act(Action::Edit(Box::new(move |doc| edit(doc))));
        assert_eq!(both(&w), (Some(false), Some((graph.clone(), true))));
        let (now, _) = open_photo(&w, 0);
        ask(&mut w, &now, renderer.clone());
        assert_eq!(
            both(&w),
            (Some(true), Some((graph.clone(), true))),
            "its own histogram has the same Levels graph"
        );
    }

    // Balance comes before Levels: the Levels graph is stale too, and its
    // new one differs.
    w.act(Action::Edit(Box::new(|doc| {
        doc.tone.balance.temperature = 40.0;
    })));
    assert_eq!(both(&w), (Some(false), Some((graph.clone(), false))));
    let (balanced, _) = open_photo(&w, 0);
    ask(&mut w, &balanced, renderer.clone());
    let (picture, levels) = both(&w);
    assert_eq!(picture, Some(true));
    let (new_graph, current) = levels.unwrap();
    assert!(current);
    assert_ne!(new_graph, graph);

    // Another version of the photo: never the other version's graph.
    w.act(Action::AddVersion("Two".into()));
    assert_eq!(both(&w), (None, None));
}

/// The Curves panel's graph (Task 13): the picture going into Curves. A
/// Curves or saturation edit leaves it current and the same; a Levels edit
/// (and balance) makes it stale until its new one comes.
#[test]
fn the_curves_graph_stays_current_through_a_curves_edit_and_not_a_levels_one() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 600, 400);
    w.open(&scan);
    let graph = |w: &World| {
        let view = w.session.view();
        let photo = view.photo.unwrap();
        photo
            .shown_curves_histogram()
            .map(|now| (now.histogram.clone(), now.current))
    };
    assert_eq!(graph(&w), None, "nothing is kept yet");

    let (a, renderer) = open_photo(&w, 0);
    ask(&mut w, &a, renderer.clone());
    let (first, current) = graph(&w).unwrap();
    assert!(current);
    assert_eq!(first.pixels, 600 * 400);

    for edit in [
        Box::new(|doc: &mut pe_engine::EditDoc| {
            doc.tone.curves.master.points = vec![[0.0, 0.1], [1.0, 1.0]]
        }) as Box<dyn Fn(&mut pe_engine::EditDoc) + Send>,
        Box::new(|doc: &mut pe_engine::EditDoc| doc.tone.saturation.saturation = 30.0),
    ] {
        w.act(Action::Edit(Box::new(move |doc| edit(doc))));
        assert_eq!(graph(&w), Some((first.clone(), true)));
        let (now, _) = open_photo(&w, 0);
        ask(&mut w, &now, renderer.clone());
        assert_eq!(graph(&w), Some((first.clone(), true)));
    }

    // Levels comes before Curves: stale, and its new graph differs.
    w.act(Action::Edit(Box::new(|doc| {
        doc.tone.levels.master.gamma = 1.8;
    })));
    assert_eq!(graph(&w), Some((first.clone(), false)));
    let (levelled, _) = open_photo(&w, 0);
    ask(&mut w, &levelled, renderer.clone());
    let (second, current) = graph(&w).unwrap();
    assert!(current);
    assert_ne!(second, first);

    // Another version: never the other version's graph.
    w.act(Action::AddVersion("Two".into()));
    assert_eq!(graph(&w), None);
}
