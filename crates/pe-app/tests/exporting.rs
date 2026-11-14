//! Exporting through the session (plan, Task 16).
#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::export::folder_memory::load_folder_memory;
use pe_app::session::{Action, CloseStep, ExportRequest};
use pe_app::worker::JobKind;
use pe_engine::{ExportFormat, ExportSize, ExportSpec, InputProfileChoice, OutputProfile};
use pe_io::ExportMeta;
use std::fs;
use std::path::{Path, PathBuf};

fn tiff() -> ExportSpec {
    ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: true,
        },
        size: ExportSize::Original,
        profile: OutputProfile::Source,
    }
}

fn request(dest: &Path) -> ExportRequest {
    ExportRequest {
        spec: tiff(),
        details: ExportMeta {
            film_stock: Some("Kodak Gold 200".into()),
            ..ExportMeta::default()
        },
        include_details: true,
        dest: dest.to_path_buf(),
    }
}

fn exports_dir(w: &World) -> PathBuf {
    let dir = w.root.path().join("exports");
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn last(w: &World) -> Option<Result<PathBuf, String>> {
    w.session.view().exports.last.clone()
}

fn queued(w: &World) -> usize {
    w.session.view().exports.queued
}

fn running(w: &World) -> bool {
    w.session.view().exports.running.is_some()
}

fn parts(dir: &Path) -> usize {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .count()
}

#[test]
fn an_export_writes_the_file_and_keeps_the_details() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let dest = exports_dir(&w).join("frame.tif");
    w.act(Action::Export(request(&dest)));
    w.settle("the export", |w| last(w).is_some());
    assert_eq!(last(&w), Some(Ok(dest.clone())));
    assert!(dest.exists());
    // The details are kept with the photo and its folder, with the folder
    // exported to.
    assert_eq!(
        w.state().export_meta().film_stock.as_deref(),
        Some("Kodak Gold 200")
    );
    w.settle("the folder to remember", |w| {
        let memory = load_folder_memory(&w.dirs().config, &w.scans());
        memory.last_export_folder.as_deref() == dest.parent()
            && memory.meta.film_stock.as_deref() == Some("Kodak Gold 200")
    });
    w.act(Action::DismissExportResult);
    assert_eq!(last(&w), None);
}

#[test]
fn export_queue_rules_in_the_session() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let b = w.scan("b.tif", 300, 200);
    let out = exports_dir(&w);
    w.open(&a);
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&out.join("a1.tif"))));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    assert!(running(&w));
    // The same opening: it waits.
    w.act(Action::Export(request(&out.join("a2.tif"))));
    assert_eq!(queued(&w), 1);
    assert_eq!(last(&w), None);
    // Another photo: refused.
    w.open(&b);
    w.act(Action::Export(request(&out.join("b.tif"))));
    assert_eq!(
        last(&w),
        Some(Err("Wait for the current export to finish.".into()))
    );
    // The same file opened again is a new opening: refused too.
    w.act(Action::DismissExportResult);
    w.open(&a);
    w.act(Action::Export(request(&out.join("a3.tif"))));
    assert_eq!(
        last(&w),
        Some(Err("Wait for the current export to finish.".into()))
    );
    w.act(Action::DismissExportResult);
    // Released: the two from the first opening are written, one after the
    // other, and nothing else.
    w.jobs.release(JobKind::Export);
    w.settle("both exports", |w| !running(w) && queued(w) == 0);
    assert!(out.join("a1.tif").exists());
    assert!(out.join("a2.tif").exists());
    assert!(!out.join("b.tif").exists());
    assert!(!out.join("a3.tif").exists());
    assert_eq!(w.jobs.count(JobKind::Export), 2);
}

#[test]
fn reopening_does_not_multiply_level0() {
    let mut w = World::new();
    let a = w.scan("a.tif", 400, 300);
    let b = w.scan("b.tif", 400, 300);
    let out = exports_dir(&w);
    w.open(&b);
    let one_photo = w.mem.used();
    w.open(&a);
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&out.join("a.tif"))));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    w.open(&b);
    w.open(&a);
    w.act(Action::Export(request(&out.join("a again.tif"))));
    assert!(matches!(last(&w), Some(Err(_))));
    // The open photo, and the one level 0 the export holds.
    let level0 = 400 * 300 * 3;
    assert!(
        w.mem.used() <= one_photo + level0,
        "{} > {}",
        w.mem.used(),
        one_photo + level0
    );
    w.jobs.release(JobKind::Export);
    w.settle("the export", |w| !running(w));
}

#[test]
fn queued_exports_across_rebuilds_hold_one_level0() {
    let mut w = World::new();
    let a = w.scan("a.tif", 400, 300);
    let b = w.scan("b.tif", 400, 300);
    let out = exports_dir(&w);
    w.open(&b);
    let b_alone = w.mem.used();
    w.open(&a);
    let a_open = w.mem.used();
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&out.join("0.tif"))));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    for (i, profile) in [
        InputProfileChoice::AdobeRgb,
        InputProfileChoice::Srgb,
        InputProfileChoice::AdobeRgb,
        InputProfileChoice::Srgb,
    ]
    .into_iter()
    .enumerate()
    {
        w.act(Action::Edit(Box::new(move |doc| {
            doc.input_profile = profile
        })));
        w.settle("the rebuild", |w| w.idle());
        w.act(Action::Export(request(&out.join(format!("{}.tif", i + 1)))));
    }
    assert_eq!(queued(&w), 4);
    // Every export shares the photo's one level 0, and the superseded
    // reduced levels have gone.
    assert_eq!(w.mem.used(), a_open);
    // Left while they wait: only its level 0 stays, with B's photo.
    w.open(&b);
    assert_eq!(w.mem.used(), b_alone + 400 * 300 * 3);
    w.jobs.release(JobKind::Export);
    w.settle("the exports", |w| !running(w) && queued(w) == 0);
    for i in 0..5 {
        assert!(out.join(format!("{i}.tif")).exists(), "{i}");
    }
    w.settle("level 0 to go", |w| w.mem.used() == b_alone);
}

#[test]
fn closing_while_exporting_asks_and_cancelling_leaves_no_part_file() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let out = exports_dir(&w);
    w.open(&a);
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&out.join("a.tif"))));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    w.act(Action::RequestClose);
    w.pump();
    assert_eq!(w.session.view().close, Some(CloseStep::AskExports));
    w.act(Action::CancelExports);
    w.jobs.release(JobKind::Export);
    w.settle("the window to close", |w| w.closed);
    assert!(!out.join("a.tif").exists());
    assert_eq!(parts(&out), 0);
}
