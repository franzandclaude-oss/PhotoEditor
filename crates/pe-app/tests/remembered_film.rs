//! The film chosen for one scan becomes the starting point for the other
//! scans in its folder (Task 14: "Changing Film or Souped also updates
//! `FolderMemory.film` for the scan's folder").
#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::export::folder_memory::load_folder_memory;
use pe_app::session::Action;
use pe_engine::{FilmKind, FilmSetup};

fn set_film(w: &mut World, film: FilmKind, souped: bool) {
    w.act(Action::Edit(Box::new(move |doc| {
        doc.film.film = film;
        doc.film.souped = souped;
    })));
}

fn remembered(w: &World) -> Option<FilmSetup> {
    load_folder_memory(&w.dirs().config, &w.scans()).film
}

#[test]
fn film_chosen_for_one_scan_is_the_start_for_the_next() {
    let mut w = World::new();
    let first = w.scan("one.tif", 300, 200);
    let second = w.scan("two.tif", 300, 200);
    w.open(&first);
    set_film(&mut w, FilmKind::Slide, true);
    w.settle("the folder to remember the film", |w| {
        remembered(w).is_some_and(|f| f.film == FilmKind::Slide && f.souped)
    });

    w.open(&second);
    let film = &w.state().doc().film;
    assert_eq!(film.film, FilmKind::Slide);
    assert!(film.souped);
}

#[test]
fn the_last_film_chosen_is_the_one_remembered() {
    let mut w = World::new();
    let scan = w.scan("one.tif", 300, 200);
    w.open(&scan);
    for (film, souped) in [
        (FilmKind::Slide, true),
        (FilmKind::BwNegative, false),
        (FilmKind::Slide, false),
        (FilmKind::ColourNegative, true),
    ] {
        set_film(&mut w, film, souped);
    }
    w.settle("the folder to remember the film", |w| {
        remembered(w).is_some_and(|f| f.film == FilmKind::ColourNegative && f.souped)
    });
    // Nothing older arrives afterwards.
    w.pump_for(300);
    let film = remembered(&w).unwrap();
    assert_eq!((film.film, film.souped), (FilmKind::ColourNegative, true));
}

#[test]
fn other_edits_leave_the_folder_alone() {
    let mut w = World::new();
    let scan = w.scan("one.tif", 300, 200);
    w.open(&scan);
    w.rotate();
    w.save();
    w.pump_for(300);
    assert_eq!(remembered(&w), None);
}

/// A drag step goes through the same bookkeeping as an edit (Task 11): a
/// film chosen by dragging is remembered for the folder too.
#[test]
fn a_film_changed_by_a_drag_step_is_remembered_too() {
    let mut w = World::new();
    let first = w.scan("one.tif", 300, 200);
    let second = w.scan("two.tif", 300, 200);
    w.open(&first);
    let token = w.session.drag_token().unwrap();
    w.act(Action::StartDrag(token));
    w.act(Action::EditDrag {
        token,
        tag: "film",
        edit: Box::new(|doc| {
            doc.film.film = FilmKind::Slide;
            doc.film.souped = true;
        }),
    });
    w.act(Action::EndDrag(token));
    w.settle("the folder to remember the film", |w| {
        remembered(w).is_some_and(|f| f.film == FilmKind::Slide && f.souped)
    });
    w.open(&second);
    assert_eq!(w.state().doc().film.film, FilmKind::Slide);
}
