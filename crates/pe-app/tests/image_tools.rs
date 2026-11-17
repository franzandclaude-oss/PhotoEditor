//! Samples from the image and the tools that use them (Task 12): a late
//! reply never lands on the wrong photo, version or document, nor after the
//! tool use it was for has ended (B5, S2-M3, S2-M3-R1). Every test drives a
//! real `Session` and the real worker; a sample is held back by the job
//! hook until the test lets it go, so what comes first is the test's choice.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use pe_app::drag::DragToken;
use pe_app::panels::levels::{Eyedropper, ToolKind};
use pe_app::photo_state::Resolution;
use pe_app::session::{Action, Effect};
use pe_app::tools::{
    CurveChannel, LiveToolUse, SampleOutcome, SamplePurpose, ToolUse, handle_sample,
};
use pe_app::worker::{Job, JobKind, SAMPLE_RADIUS};
use pe_engine::{EditDoc, Levels, ToneTrace};
use std::path::PathBuf;
use std::sync::Arc;

const BLACK: SamplePurpose = SamplePurpose::Eyedropper(ToolKind::Levels, Eyedropper::Black);
const WHITE: SamplePurpose = SamplePurpose::Eyedropper(ToolKind::Levels, Eyedropper::White);
const MARKER: SamplePurpose = SamplePurpose::CurveMarker(CurveChannel::Master);

// ----------------------------------------------------------------- helpers

/// A photo open, with one plain edit made so that Undo has something to
/// undo.
fn open_photo() -> (World, PathBuf) {
    let mut w = World::new();
    let a = w.scan("a.tif", 700, 500);
    w.open(&a);
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.tone.levels.master.gamma = 1.2
    })));
    (w, a)
}

fn uses(w: &World) -> Vec<LiveToolUse> {
    w.session
        .view()
        .photo
        .map(|photo| photo.tool_uses)
        .unwrap_or_default()
}

/// Begins a use of a tool and says which it is.
fn begin(w: &mut World, purpose: SamplePurpose) -> ToolUse {
    w.act(Action::BeginToolUse(purpose));
    uses(w)
        .into_iter()
        .find(|live| live.purpose == purpose)
        .unwrap_or_else(|| panic!("{purpose:?} did not begin"))
        .id
}

/// Presses the photo for `tool_use`, at a place with a colour.
fn ask(w: &mut World, tool_use: ToolUse, purpose: SamplePurpose) {
    w.act(Action::Sample {
        tool_use,
        purpose,
        level: 0,
        at: [100, 100],
    });
}

fn sampled(w: &World) -> Vec<(SamplePurpose, ToneTrace)> {
    w.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Sampled { purpose, trace } => Some((*purpose, *trace)),
            _ => None,
        })
        .collect()
}

/// What the window does with the samples that have come: an edit, against
/// the document as it is now. The same code the window runs.
fn take_samples(w: &mut World) -> usize {
    let taken = sampled(w);
    w.effects.retain(|e| !matches!(e, Effect::Sampled { .. }));
    for (purpose, trace) in &taken {
        let doc = (**w.state().doc()).clone();
        if let SampleOutcome::Edit(edit) = handle_sample(&doc, false, *purpose, *trace) {
            w.act(Action::Edit(edit));
        }
    }
    taken.len()
}

fn levels(w: &World) -> Levels {
    w.state().doc().tone.levels.clone()
}

/// Waits for the session to have taken in `n` replies in all, used or not.
fn wait_replies(w: &mut World, n: u64) {
    w.settle("a sample's reply", |w| w.session.sample_results() >= n);
}

/// The open photo's own fields, for asking the worker directly, as a late
/// reply would come.
fn sample_job(w: &World, tool_use: ToolUse, seq: u64, purpose: SamplePurpose) -> Job {
    let view = w.session.view();
    let photo = view.photo.unwrap();
    Job::Sample {
        photo: photo.state.photo,
        opening: photo.generation,
        version: photo.state.current_version(),
        doc: Arc::clone(photo.state.doc()),
        tool_use,
        seq,
        renderer: Arc::downgrade(photo.renderer),
        level: 0,
        at: [100, 100],
        purpose,
    }
}

// ----------------------------------------------------------------- replies

#[test]
fn a_current_sample_reaches_the_window_once() {
    let (mut w, _a) = open_photo();
    let tool = begin(&mut w, BLACK);
    ask(&mut w, tool, BLACK);
    wait_replies(&mut w, 1);
    let got = sampled(&w);
    assert_eq!(got.len(), 1, "{:?}", w.effects);
    assert_eq!(got[0].0, BLACK);
    assert!(got[0].1.levels_in.iter().all(|v| v.is_finite()));
    // The sample's radius is the plan's.
    assert_eq!(SAMPLE_RADIUS, 2);
}

#[test]
fn a_levels_eyedropper_click_completes_after_release() {
    let (mut w, _a) = open_photo();
    let before = levels(&w);
    let tool = begin(&mut w, BLACK);
    // The click is complete at the press: its sample is held back past the
    // release of the mouse button, which is nothing to an eyedropper.
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, tool, BLACK);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    w.pump_for(30);
    assert_eq!(levels(&w), before, "nothing yet");
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 1);
    // Exactly one edit, one undo step.
    assert_eq!(take_samples(&mut w), 1);
    let after = levels(&w);
    assert!(after.red.in_black > 0.0 || after.green.in_black > 0.0);
    assert_eq!(after.master, before.master);
    w.act(Action::Undo);
    assert_eq!(levels(&w), before, "one Undo is back to before the click");
    w.act(Action::Undo);
    assert_eq!(levels(&w), Levels::default(), "and the click was one step");
    // The eyedropper was ended by the Undo; the use it had is gone.
    assert!(uses(&w).is_empty());
}

#[test]
fn stale_sample_is_ignored_after_switch() {
    let (mut w, _a) = open_photo();
    let b = w.scan("b.tif", 720, 500);
    let tool = begin(&mut w, BLACK);
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, tool, BLACK);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    // Another photo is opened while the sample is out.
    w.open(&b);
    let doc_b = (**w.state().doc()).clone();
    assert!(uses(&w).is_empty(), "the uses went with the old photo");
    w.jobs.release(JobKind::Sample);
    w.pump_for(200);
    assert!(sampled(&w).is_empty(), "{:?}", w.effects);
    assert_eq!(**w.state().doc(), doc_b, "the other photo is untouched");
}

/// A reply whose photo, opening, version or document is not the open one's
/// is dropped, though its tool use is live (B5).
#[test]
fn a_sample_for_another_photo_version_or_document_is_dropped() {
    let (mut w, _a) = open_photo();
    let tool = begin(&mut w, BLACK);
    let seq = std::cell::Cell::new(0u64);
    let offer = |w: &mut World, make: &dyn Fn(Job) -> Job| -> bool {
        seq.set(seq.get() + 1);
        let before = sampled(w).len();
        let results = w.session.sample_results();
        let job = make(sample_job(w, tool, seq.get(), BLACK));
        w.session.worker().submit(job);
        wait_replies(w, results + 1);
        sampled(w).len() > before
    };
    // One that is right gets through (so the others fail for their own
    // reason).
    assert!(offer(&mut w, &|job| job), "a current sample is kept");
    let changed = |job: Job, f: &dyn Fn(&mut Job)| -> Job {
        let mut job = job;
        f(&mut job);
        job
    };
    assert!(
        !offer(&mut w, &|job| changed(job, &|j| {
            if let Job::Sample { photo, .. } = j {
                *photo += 1
            }
        })),
        "another photo's"
    );
    assert!(
        !offer(&mut w, &|job| changed(job, &|j| {
            if let Job::Sample { opening, .. } = j {
                *opening += 1
            }
        })),
        "from another opening of the photo (before a rebuild)"
    );
    assert!(
        !offer(&mut w, &|job| changed(job, &|j| {
            if let Job::Sample { version, .. } = j {
                *version += 1
            }
        })),
        "another version's"
    );
    // A document edited away: the reply is for the one before.
    let old = sample_job(&w, tool, 100, BLACK);
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.tone.levels.red.gamma = 1.4
    })));
    seq.set(100);
    let before = sampled(&w).len();
    let results = w.session.sample_results();
    w.session.worker().submit(old);
    wait_replies(&mut w, results + 1);
    assert_eq!(
        sampled(&w).len(),
        before,
        "for the document before the edit"
    );
    // And one for the document now is kept.
    assert!(offer(&mut w, &|job| job));
}

#[test]
fn a_sample_after_esc_makes_no_edit() {
    let (mut w, _a) = open_photo();
    let before = levels(&w);
    let tool = begin(&mut w, BLACK);
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, tool, BLACK); // a complete click
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    w.act(Action::EndImageTools); // Esc
    assert!(uses(&w).is_empty());
    // The same tool chosen again is a new use: the old reply is not its.
    let again = begin(&mut w, BLACK);
    assert_ne!(again, tool);
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 1);
    assert_eq!(take_samples(&mut w), 0);
    assert_eq!(levels(&w), before, "no edit");
    w.act(Action::Undo);
    assert_eq!(levels(&w).master.gamma, 1.0, "and no step was added");
}

#[test]
fn a_sample_after_another_tool_makes_no_edit() {
    let (mut w, _a) = open_photo();
    let before = levels(&w);
    let black = begin(&mut w, BLACK);
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, black, BLACK);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    // Another eyedropper is chosen: the first use ends.
    let white = begin(&mut w, WHITE);
    assert_eq!(uses(&w).len(), 1);
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 1);
    assert_eq!(take_samples(&mut w), 0);
    assert_eq!(levels(&w), before);
    // The new tool's own click works.
    ask(&mut w, white, WHITE);
    wait_replies(&mut w, 2);
    assert_eq!(take_samples(&mut w), 1);
    assert_ne!(levels(&w), before);
}

#[test]
fn replies_out_of_order_keep_the_newest() {
    let (mut w, _a) = open_photo();
    let tool = begin(&mut w, BLACK);
    // The newer reply comes first, then the older one, as two samples on
    // two threads may finish. The first is not turned into an edit, so the
    // document stays the one both were asked for.
    let mut results = 0;
    let mut deliver = |w: &mut World, seq: u64| -> usize {
        results += 1;
        let job = sample_job(w, tool, seq, BLACK);
        w.session.worker().submit(job);
        wait_replies(w, results);
        sampled(w).len()
    };
    assert_eq!(deliver(&mut w, 5), 1, "the newest is taken");
    assert_eq!(deliver(&mut w, 3), 1, "an older one is dropped");
    assert_eq!(deliver(&mut w, 5), 1, "and so is the same one twice");
    assert_eq!(deliver(&mut w, 6), 2, "a newer one still is taken");
}

// ------------------------------------------------------ lifetimes by purpose

#[test]
fn at_most_one_live_use_per_purpose() {
    let (mut w, _a) = open_photo();
    let first = begin(&mut w, BLACK);
    let second = begin(&mut w, WHITE);
    assert_ne!(first, second);
    let live = uses(&w);
    assert_eq!(live.len(), 1, "another eyedropper replaces the first");
    assert_eq!(live[0].purpose, WHITE);

    // The three purposes are live together.
    w.act(Action::StartDrag(DragToken {
        photo: w.session.view().photo.unwrap().state.photo,
        version: 0,
        id: 77,
    }));
    let point = SamplePurpose::CurvePoint {
        channel: CurveChannel::Master,
        drag: DragToken {
            photo: w.session.view().photo.unwrap().state.photo,
            version: 0,
            id: 77,
        },
    };
    begin(&mut w, MARKER);
    begin(&mut w, point);
    assert_eq!(uses(&w).len(), 3);
    // A new marker replaces the marker only.
    begin(&mut w, SamplePurpose::CurveMarker(CurveChannel::Red));
    assert_eq!(uses(&w).len(), 3);
    // One use ends by itself.
    let marker = uses(&w)
        .into_iter()
        .find(|l| matches!(l.purpose, SamplePurpose::CurveMarker(_)))
        .unwrap();
    w.act(Action::EndToolUse(marker.id));
    assert_eq!(uses(&w).len(), 2);
    assert!(uses(&w).iter().all(|l| l.id != marker.id));
    // Esc ends them all.
    w.act(Action::EndImageTools);
    assert!(uses(&w).is_empty());
}

#[test]
fn a_curve_point_reply_after_the_release_is_dropped() {
    let (mut w, _a) = open_photo();
    let photo = w.session.view().photo.unwrap().state.photo;
    let drag = DragToken {
        photo,
        version: 0,
        id: 5,
    };
    let point = SamplePurpose::CurvePoint {
        channel: CurveChannel::Master,
        drag,
    };
    w.act(Action::StartDrag(drag));
    let tool = begin(&mut w, point);

    // While the drag is open, its reply is delivered.
    ask(&mut w, tool, point);
    wait_replies(&mut w, 1);
    assert_eq!(sampled(&w).len(), 1);

    // Released before the reply: the drag ends, and so does the use.
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, tool, point);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    w.act(Action::EndDrag(drag));
    w.act(Action::EndToolUse(tool));
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 2);
    assert_eq!(sampled(&w).len(), 1, "a reply after the release is dropped");

    // The drag's own token is enough: with the use still live, a reply for
    // a drag that is no longer the open one is dropped, and a reply never
    // starts a drag.
    let tool = begin(&mut w, point);
    ask(&mut w, tool, point);
    wait_replies(&mut w, 3);
    assert_eq!(sampled(&w).len(), 1, "the drag is closed");
    assert!(w.session.view().photo.unwrap().drag.is_none());
}

#[test]
fn the_curve_marker_outlives_a_release_but_not_a_channel_change() {
    let (mut w, _a) = open_photo();
    let marker = begin(&mut w, MARKER);
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, marker, MARKER);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    // A mouse release (a drag that came and went) doesn't touch it.
    let photo = w.session.view().photo.unwrap().state.photo;
    let other = DragToken {
        photo,
        version: 0,
        id: 9,
    };
    w.act(Action::StartDrag(other));
    w.act(Action::EndDrag(other));
    assert_eq!(uses(&w).len(), 1, "a release is not the marker's end");
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 1);
    assert_eq!(sampled(&w).len(), 1, "its reply after the release is kept");

    // A channel change: the app ends the use and begins a new one.
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, marker, MARKER);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 2
    });
    w.act(Action::EndToolUse(marker));
    let red = SamplePurpose::CurveMarker(CurveChannel::Red);
    begin(&mut w, red);
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 2);
    assert_eq!(
        sampled(&w).len(),
        1,
        "a reply for the old channel is dropped"
    );
}

#[test]
fn what_ends_a_tool_use_ends_it() {
    type Make = fn() -> Action;
    let ending: [(&str, Make); 12] = [
        ("Undo", || Action::Undo),
        ("Redo", || Action::Redo),
        ("RequestClose", || Action::RequestClose),
        ("CloseAnyway", || Action::CloseAnyway),
        ("AddVersion", || Action::AddVersion("Two".into())),
        ("DeleteVersion", || Action::DeleteVersion(0)),
        ("SwitchVersion", || Action::SwitchVersion(0)),
        ("Resolve", || Action::Resolve(Resolution::KeepEdits)),
        ("DiscardUnsaved", || Action::DiscardUnsaved),
        ("Reload", || Action::Reload),
        ("Open", || Action::Open(PathBuf::from("other.tif"))),
        ("Esc", || Action::EndImageTools),
    ];
    for (name, make) in ending {
        let (mut w, _a) = open_photo();
        let tool = begin(&mut w, BLACK);
        w.act(make());
        assert!(uses(&w).is_empty(), "{name} ends the use");
        // A press for it after that asks nobody.
        let asked = w.jobs.count(JobKind::Sample);
        ask(&mut w, tool, BLACK);
        w.pump_for(20);
        assert_eq!(w.jobs.count(JobKind::Sample), asked, "{name}: asked anyway");
    }

    // An edit does not: the eyedropper's own click is one, and it goes on
    // for the next. So do a rename and the export's details.
    for edit in [
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.tone.levels.red.gamma = 1.1
        })),
        Action::RenameVersion(0, "First".into()),
    ] {
        let (mut w, _a) = open_photo();
        let tool = begin(&mut w, BLACK);
        w.act(edit);
        assert_eq!(uses(&w).len(), 1);
        assert_eq!(uses(&w)[0].id, tool);
    }
}

#[test]
fn a_tool_cannot_begin_while_another_photo_is_being_opened() {
    let (mut w, _a) = open_photo();
    w.jobs.hold(JobKind::Load);
    w.act(Action::Open(PathBuf::from("other.tif")));
    w.act(Action::BeginToolUse(BLACK));
    assert!(uses(&w).is_empty(), "the photo is view-only");
    w.jobs.release(JobKind::Load);
}

#[test]
fn a_press_for_a_use_that_is_not_live_asks_nobody() {
    let (mut w, _a) = open_photo();
    let tool = begin(&mut w, BLACK);
    // A use that was never begun, and one for another purpose than it was
    // begun with.
    ask(&mut w, ToolUse(9_999), BLACK);
    ask(&mut w, tool, WHITE);
    w.pump_for(20);
    assert_eq!(w.jobs.count(JobKind::Sample), 0);
    ask(&mut w, tool, BLACK);
    wait_replies(&mut w, 1);
    assert_eq!(w.jobs.count(JobKind::Sample), 1);
}

#[test]
fn an_edit_from_a_sample_is_worked_out_on_the_document_then() {
    // The window turns a reply into an edit when it comes. A document
    // changed meanwhile only by something the sample didn't concern keeps
    // its other changes.
    let (mut w, _a) = open_photo();
    let tool = begin(&mut w, BLACK);
    ask(&mut w, tool, BLACK);
    wait_replies(&mut w, 1);
    let (purpose, trace) = sampled(&w)[0];
    // The edit is made, as the window would, on a document whose green
    // channel has been changed since the sample was traced.
    let mut now = (**w.state().doc()).clone();
    now.tone.levels.green.gamma = 2.0;
    now.tone.levels.red.in_white = 0.3;
    let SampleOutcome::Edit(edit) = handle_sample(&now, false, purpose, trace) else {
        panic!("an eyedropper click is an edit");
    };
    let mut made = now.clone();
    edit(&mut made);
    assert_eq!(made.tone.levels.green.gamma, 2.0);
    assert!(made.tone.levels.red.in_black <= 0.3 - 2.0 / 255.0 + 1e-6);
    assert_eq!(made.tone.validate(), Ok(()));
}
