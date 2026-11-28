//! The film chosen for one scan becomes the starting point for the other
//! scans in its folder (Task 14: "Changing Film or Souped also updates
//! `FolderMemory.film` for the scan's folder").
#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::export::folder_memory::{load_folder_memory, memory_path};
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

/// For a timeout: what is in the folder-memory directory, the file name
/// the app works out for this scan folder, and whether the folder resolves.
/// (Written to find out why this test once timed out on Windows.)
fn memory_report(w: &World) -> String {
    use std::fmt::Write;
    let scans = w.scans();
    let canonical = std::fs::canonicalize(&scans);
    let dir = w.dirs().config.join("folders");
    let mut out = String::new();
    let _ = writeln!(out, "scan folder: {}", scans.display());
    let _ = writeln!(out, "canonicalize: {canonical:?}");
    let _ = writeln!(
        out,
        "the app's file: {}",
        memory_path(&w.dirs().config, &scans).display()
    );
    let _ = writeln!(out, "memory directory: {}", dir.display());
    match std::fs::read_dir(&dir) {
        Err(e) => {
            let _ = writeln!(out, "cannot list it: {e}");
        }
        Ok(entries) => {
            for entry in entries.flatten() {
                let path = entry.path();
                let meta = entry.metadata();
                let _ = writeln!(
                    out,
                    "- {} size {:?} modified {:?}",
                    path.display(),
                    meta.as_ref().map(|m| m.len()),
                    meta.as_ref().ok().and_then(|m| m.modified().ok()),
                );
                match std::fs::read(&path) {
                    Ok(bytes) => {
                        let _ = writeln!(out, "  contents: {}", String::from_utf8_lossy(&bytes));
                    }
                    Err(e) => {
                        let _ = writeln!(out, "  cannot read: {e}");
                    }
                }
            }
        }
    }
    out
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
    w.settle_with(
        "the folder to remember the film",
        |w| remembered(w).is_some_and(|f| f.film == FilmKind::ColourNegative && f.souped),
        memory_report,
    );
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

fn tick_and_check(set: fn(&mut FilmSetup), seen: fn(&FilmSetup) -> bool) {
    let mut w = World::new();
    let first = w.scan("one.tif", 300, 200);
    let second = w.scan("two.tif", 300, 200);
    w.open(&first);
    w.act(Action::Edit(Box::new(move |doc| set(&mut doc.film))));
    w.settle("the folder to remember the tick", |w| {
        remembered(w).is_some_and(|f| seen(&f))
    });
    w.open(&second);
    assert!(seen(&w.state().doc().film));
}

#[test]
fn ticking_redscale_is_remembered_for_the_folder() {
    tick_and_check(|f| f.redscale = true, |f| f.redscale);
}

#[test]
fn ticking_cross_processed_is_remembered_for_the_folder() {
    tick_and_check(|f| f.cross_processed = true, |f| f.cross_processed);
}

/// An older folder-memory file (no new ticks) still reads; and a newer one
/// with extra unknown fields still reads too.
#[test]
fn folder_memory_reads_older_and_newer_files() {
    let old: pe_app::export::folder_memory::FolderMemory = serde_json::from_str(
        r#"{"film":{"scan_type":"RawNegative","film":"Slide","souped":true}}"#,
    )
    .unwrap();
    let film = old.film.unwrap();
    assert!(film.souped && !film.redscale && !film.cross_processed);
    let newer: pe_app::export::folder_memory::FolderMemory = serde_json::from_str(
        r#"{"film":{"film":"Slide","redscale":true,"future_field":3},"future":1}"#,
    )
    .unwrap();
    assert!(newer.film.unwrap().redscale);
}
