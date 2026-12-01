//! Samples from the image and the tools that use them (Task 12): a late
//! reply never lands on the wrong photo, version or document, nor after the
//! tool use it was for has ended (B5, S2-M3, S2-M3-R1). Every test drives a
//! real `Session` and the real worker; a sample is held back by the job
//! hook until the test lets it go, so what comes first is the test's choice.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use pe_app::drag::{DragDriver, DragToken};
use pe_app::panels::levels::{Eyedropper, ToolKind};
use pe_app::photo_state::Resolution;
use pe_app::session::{Action, Effect};
use pe_app::tools::{
    CurveChannel, CurveTools, LiveToolUse, SampleOutcome, SamplePurpose, Taken, ToolUse,
    curve_input, handle_sample, take_samples as take_samples_now,
};
use pe_app::view::viewer::ImageClick;
use pe_app::worker::{Job, JobKind, SAMPLE_RADIUS};
use pe_engine::{Curve, Curves, EditDoc, Levels, ToneTrace};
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
            Effect::Sampled { purpose, trace, .. } => Some((*purpose, *trace)),
            _ => None,
        })
        .collect()
}

/// What the window does with the samples that have come: an edit, against
/// the document as it is now. The window's own code (`tools::take_samples`).
fn take_samples(w: &mut World) -> usize {
    let taken = sampled(w).len();
    take_samples_now(
        &mut w.session,
        &mut w.effects,
        w.now,
        &mut CurveTools::default(),
    );
    taken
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
    sample_job_at(w, tool_use, seq, purpose, [100, 100])
}

fn sample_job_at(
    w: &World,
    tool_use: ToolUse,
    seq: u64,
    purpose: SamplePurpose,
    at: [u32; 2],
) -> Job {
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
        at,
        purpose,
    }
}

/// The samples the session asks the worker for are not made (they fail at
/// their start), so that what the test submits itself is all that comes
/// back, in the order and at the time it chooses. `n` samples are asked.
fn ask_unanswered(w: &mut World, tool_use: ToolUse, purpose: SamplePurpose, n: usize) {
    for i in 0..n {
        w.jobs.fail_nth(JobKind::Sample, i, "not made");
    }
    for _ in 0..n {
        ask(w, tool_use, purpose);
    }
    w.settle("the asked samples to start", |w| {
        w.jobs.count(JobKind::Sample) == n
    });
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
// What this shows: a sample out when another photo opens changes nothing.
// (The plan's `stale_sample_is_ignored_after_switch`, a reply that arrives
// for the wrong photo, is the photo and version rows of
// `a_sample_for_another_photo_version_or_document_is_dropped`: here the
// reply never arrives, since the old photo's renderer goes with it and the
// tile cache then names the other scan.)
fn a_sample_in_flight_during_a_photo_switch_changes_nothing() {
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
    // One sample is asked (and not made): its number, 1, is the newest, so
    // the replies below are dropped for their own fault and no other.
    ask_unanswered(&mut w, tool, BLACK, 1);
    let offer = |w: &mut World, make: &dyn Fn(Job) -> Job| -> bool {
        let before = sampled(w).len();
        let results = w.session.sample_results();
        let job = make(sample_job(w, tool, 1, BLACK));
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
    let old = sample_job(&w, tool, 1, BLACK);
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.tone.levels.red.gamma = 1.4
    })));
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
    // Three presses; their replies come in the order the test chooses. Only
    // the newest press's counts, whenever it comes and whatever came
    // before (decision 101).
    ask_unanswered(&mut w, tool, BLACK, 3);
    let mut results = 0;
    let mut deliver = |w: &mut World, seq: u64| -> usize {
        results += 1;
        let job = sample_job(w, tool, seq, BLACK);
        w.session.worker().submit(job);
        wait_replies(w, results);
        sampled(w).len()
    };
    assert_eq!(deliver(&mut w, 2), 0, "an older press's, first: dropped");
    assert_eq!(deliver(&mut w, 1), 0, "the oldest's: dropped");
    assert_eq!(deliver(&mut w, 3), 1, "the newest is taken");
    assert_eq!(
        deliver(&mut w, 2),
        1,
        "and an older one after it is dropped"
    );
}

/// Two presses, both asked of the same document: the second's reply is the
/// one that counts, whichever comes first, so the result doesn't depend on
/// timing (decision 101). The first's edit would have changed the document
/// and dropped the second's.
#[test]
fn only_the_newest_press_counts_whatever_the_order() {
    let (mut w, _a) = open_photo();
    let tool = begin(&mut w, BLACK);
    let before = levels(&w);
    w.jobs.hold(JobKind::Sample);
    for x in [100, 300] {
        w.act(Action::Sample {
            tool_use: tool,
            purpose: BLACK,
            level: 0,
            at: [x, 200],
        });
    }
    w.settle("both samples to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 2
    });
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 2);
    let got = sampled(&w);
    assert_eq!(got.len(), 1, "{:?}", w.effects);
    // It is the second press's.
    let expected = {
        let view = w.session.view();
        let photo = view.photo.unwrap();
        photo
            .renderer
            .sample(photo.state.doc(), 0, 300, 200, 2)
            .unwrap()
    };
    assert_eq!(got[0].1, expected);
    take_samples(&mut w);
    assert_ne!(levels(&w), before, "the edit was made");
}

/// A sample and a later result of the same pump (a profile file read) that
/// changes the document: the sample was traced under the old profile, so
/// its edit is not made on the new document (decision 95).
#[test]
fn a_sample_is_dropped_when_a_profile_arrives_after_it_in_the_same_pump() {
    let (mut w, _a) = open_photo();
    let profile = w.root.path().join("colour.icc");
    std::fs::write(&profile, pe_color::IccProfile::adobe_rgb().bytes()).unwrap();
    let tool = begin(&mut w, BLACK);
    let before = levels(&w);
    w.jobs.hold(JobKind::Sample);
    w.jobs.hold(JobKind::ReadProfile);
    ask(&mut w, tool, BLACK);
    w.act(Action::ChooseProfileFile(profile));
    w.settle("both jobs to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1 && w.jobs.waiting(JobKind::ReadProfile) == 1
    });
    // The sample finishes first, the profile second, and neither is taken
    // in until one pump takes both.
    let waiting = |w: &World, n: usize| w.session.worker().results_waiting() == n;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    w.jobs.release(JobKind::Sample);
    while !waiting(&w, 1) {
        assert!(
            std::time::Instant::now() < deadline,
            "the sample never came"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    w.jobs.release(JobKind::ReadProfile);
    while !waiting(&w, 2) {
        assert!(
            std::time::Instant::now() < deadline,
            "the profile never came"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    w.pump();
    assert!(
        matches!(
            w.state().doc().input_profile,
            pe_engine::InputProfileChoice::Custom { .. }
        ),
        "the profile was applied in that pump"
    );
    assert!(sampled(&w).is_empty(), "{:?}", w.effects);
    assert_eq!(
        levels(&w),
        before,
        "no point measured under the old profile"
    );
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

// ----------------------------------------------------- Curves on the image

const SPAN: f32 = 400.0;

fn curves(w: &World) -> Curves {
    w.state().doc().tone.curves.clone()
}

/// The window's side of the on-image tool: the tools and the drag driver.
struct Hand {
    tools: CurveTools,
    drag: DragDriver,
}

impl Hand {
    fn new() -> Self {
        Hand {
            tools: CurveTools::default(),
            drag: DragDriver::default(),
        }
    }

    /// A press on the photo at `at`, the pointer `y` points down the
    /// screen.
    fn press(&mut self, w: &mut World, channel: CurveChannel, at: [u32; 2], y: f32) {
        let click = ImageClick { level: 0, at };
        self.tools.press(
            &mut w.session,
            &mut self.drag,
            channel,
            click,
            y,
            SPAN,
            w.now,
            &mut w.effects,
        );
    }

    /// A frame with the button `down` (or let go), the pointer at `y`, and
    /// `picked` the panel's channel.
    fn frame(&mut self, w: &mut World, down: bool, y: f32, picked: CurveChannel) {
        if !down && let Some(end) = self.drag.frame(false, false, open_drag(w)) {
            w.act(end);
        }
        self.tools.frame(
            &mut w.session,
            &mut self.drag,
            down,
            Some(y),
            picked,
            w.now,
            &mut w.effects,
        );
    }

    fn take(&mut self, w: &mut World) -> Taken {
        take_samples_now(&mut w.session, &mut w.effects, w.now, &mut self.tools)
    }
}

fn open_drag(w: &World) -> Option<DragToken> {
    w.session.view().photo.and_then(|photo| photo.drag)
}

/// The curves' input at `at` for `channel`, as the worker sees the photo.
fn input_at(w: &World, at: [u32; 2], channel: CurveChannel) -> f32 {
    let view = w.session.view();
    let photo = view.photo.unwrap();
    let trace = photo
        .renderer
        .sample(photo.state.doc(), 0, at[0], at[1], SAMPLE_RADIUS)
        .unwrap();
    curve_input(&trace, channel, false)
}

/// A pixel whose input on `channel` is well inside the scale.
fn mid_pixel(w: &World, channel: CurveChannel) -> [u32; 2] {
    (0..400)
        .map(|k| [60 + k, 100 + k / 2])
        .find(|&at| (0.2..0.8).contains(&input_at(w, at, channel)))
        .expect("a pixel with a mid value")
}

fn on_grid(v: f32) -> f32 {
    (v * 255.0).round() / 255.0
}

#[test]
fn on_image_press_adds_a_point_at_the_sampled_input() {
    let (mut w, _a) = open_photo();
    let at = mid_pixel(&w, CurveChannel::Red);
    let input = input_at(&w, at, CurveChannel::Red);
    let mut hand = Hand::new();
    hand.press(&mut w, CurveChannel::Red, at, 300.0);
    // Nothing is edited until the reply.
    assert_eq!(curves(&w), Curves::default());
    wait_replies(&mut w, 1);
    let taken = hand.take(&mut w);
    let red = curves(&w).red.points;
    assert_eq!(red.len(), 3, "{red:?}");
    assert_eq!(red[1][0], on_grid(input));
    // On the curve: adding a point does not change its shape.
    assert!((red[1][1] - red[1][0]).abs() < 1e-3, "{red:?}");
    // The panel is told, and selects the point.
    assert_eq!(taken.selected, Some(1));
    assert_eq!(taken.made.len(), 1);
    // The other channels are untouched.
    assert_eq!(curves(&w).green, Curve::identity());
    assert_eq!(curves(&w).master, Curve::identity());
    // The release ends the press; the add was one undo step.
    hand.frame(&mut w, false, 300.0, CurveChannel::Red);
    assert!(open_drag(&w).is_none());
    assert!(uses(&w).is_empty(), "the press's use ends with the release");
    w.act(Action::Undo);
    assert_eq!(curves(&w), Curves::default());
    w.act(Action::Undo);
    assert_eq!(levels(&w), Levels::default(), "and nothing else was a step");
}

#[test]
fn pressing_near_an_existing_point_takes_it() {
    let (mut w, _a) = open_photo();
    let at = mid_pixel(&w, CurveChannel::Red);
    let x = on_grid(input_at(&w, at, CurveChannel::Red));
    // A point a grid step from the input (at most 1.5/255 away), within the
    // 2/255 that takes it.
    let near = x + 1.0 / 255.0;
    let set = [[0.0, 0.0], [near, 0.7], [1.0, 1.0]];
    w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
        doc.tone.curves.red.points = set.to_vec();
    })));
    let before = curves(&w);
    let mut hand = Hand::new();
    hand.press(&mut w, CurveChannel::Red, at, 300.0);
    wait_replies(&mut w, 1);
    let taken = hand.take(&mut w);
    assert_eq!(curves(&w), before, "no point added, nothing changed");
    assert_eq!(taken.selected, Some(1), "the point is taken");
    assert!(taken.made.is_empty());
    // Dragging moves its output: one image-height is the whole range.
    hand.frame(&mut w, true, 300.0 - SPAN * 0.1, CurveChannel::Red);
    let moved = curves(&w).red.points;
    assert_eq!(moved.len(), 3);
    assert_eq!(moved[1][0], near, "the input stays");
    assert!((moved[1][1] - 0.8).abs() < 1.0 / 255.0, "{moved:?}");
    hand.frame(&mut w, false, 300.0, CurveChannel::Red);

    // A full curve: the nearest point is taken, not a 17th added.
    let (mut w, _a) = open_photo();
    let at = mid_pixel(&w, CurveChannel::Red);
    let full: Vec<[f32; 2]> = (0..16)
        .map(|i| [i as f32 / 15.0, i as f32 / 15.0])
        .collect();
    let all = full.clone();
    w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
        doc.tone.curves.red.points = all;
    })));
    let before = curves(&w);
    let mut hand = Hand::new();
    hand.press(&mut w, CurveChannel::Red, at, 300.0);
    wait_replies(&mut w, 1);
    let taken = hand.take(&mut w);
    assert_eq!(curves(&w), before);
    let input = input_at(&w, at, CurveChannel::Red);
    let nearest = full
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1[0] - input).abs().total_cmp(&(b.1[0] - input).abs()))
        .map(|(i, _)| i);
    assert_eq!(taken.selected, nearest);
    hand.frame(&mut w, false, 300.0, CurveChannel::Red);
}

#[test]
fn vertical_drag_moves_the_output() {
    let (mut w, _a) = open_photo();
    let at = mid_pixel(&w, CurveChannel::Green);
    let mut hand = Hand::new();
    hand.press(&mut w, CurveChannel::Green, at, 300.0);
    wait_replies(&mut w, 1);
    hand.take(&mut w);
    let start = curves(&w).green.points;
    assert_eq!(start.len(), 3);
    let (x, out) = (start[1][0], start[1][1]);
    // A still pointer moves nothing.
    hand.frame(&mut w, true, 300.0, CurveChannel::Green);
    assert_eq!(curves(&w).green.points, start);
    // A quarter of the image height up: a quarter of the range up.
    hand.frame(&mut w, true, 300.0 - SPAN * 0.25, CurveChannel::Green);
    let up = curves(&w).green.points;
    assert_eq!(up[1][0], x, "the input stays");
    assert!((up[1][1] - (out + 0.25)).abs() <= 1.0 / 255.0, "{up:?}");
    // And down past the bottom: held at 0.
    hand.frame(&mut w, true, 300.0 + 5.0 * SPAN, CurveChannel::Green);
    let down = curves(&w).green.points;
    assert_eq!(down[1], [x, 0.0]);
    assert_eq!(down.len(), 3);
    hand.frame(&mut w, false, 0.0, CurveChannel::Green);
    // The press and the whole drag are one undo step.
    w.act(Action::Undo);
    assert_eq!(curves(&w), Curves::default());
}

/// The input the marker shows is what a reading says for the picked
/// channel only.
#[test]
fn marker_follows_the_latest_sample_only() {
    let (mut w, _a) = open_photo();
    let (a, b) = ([100, 100], [300, 220]);
    let (want_a, want_b) = (
        input_at(&w, a, CurveChannel::Red),
        input_at(&w, b, CurveChannel::Red),
    );
    assert_ne!(want_a, want_b, "the two places differ");
    let mut tools = CurveTools::default();
    // Two asks on the same document; neither is made (they fail at their
    // start), so what the test delivers is all that comes back.
    for (i, at) in [a, b].into_iter().enumerate() {
        w.jobs.fail_nth(JobKind::Sample, i, "not made");
        tools.marker(
            &mut w.session,
            Some((CurveChannel::Red, ImageClick { level: 0, at })),
            true,
            w.now,
            &mut w.effects,
        );
        w.settle("the asked sample to start", |w| {
            w.jobs.count(JobKind::Sample) == i + 1
        });
    }
    let marker = uses(&w)[0].id;
    let purpose = SamplePurpose::CurveMarker(CurveChannel::Red);
    let mut deliver = |w: &mut World, seq: u64, at: [u32; 2], n: u64| {
        let job = sample_job_at(w, marker, seq, purpose, at);
        w.session.worker().submit(job);
        wait_replies(w, n);
        take_samples_now(&mut w.session, &mut w.effects, w.now, &mut tools);
        tools.marker_input(CurveChannel::Red)
    };
    // The newer one's reply first: it is shown. Then the older one's,
    // late: it is dropped, and the marker still shows the newer.
    assert_eq!(deliver(&mut w, 2, b, 1), Some(want_b));
    assert_eq!(deliver(&mut w, 1, a, 2), Some(want_b));
    // Not shown for a channel that is not picked.
    assert_eq!(tools.marker_input(CurveChannel::Green), None);
}

// The late replies below are all of the same, unchanged document: the
// sample is held back by the test until it lets it go (S2-M3). The press of
// a curve point and the click of an eyedropper are both let go before their
// replies on purpose, and come to different things.

#[test]
fn a_curve_press_released_before_its_sample_adds_nothing() {
    let (mut w, _a) = open_photo();
    let before = curves(&w);
    let at = mid_pixel(&w, CurveChannel::Red);
    let mut hand = Hand::new();
    w.jobs.hold(JobKind::Sample);
    hand.press(&mut w, CurveChannel::Red, at, 300.0);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    // The button is let go: the press ends, with its drag.
    hand.frame(&mut w, false, 300.0, CurveChannel::Red);
    assert!(open_drag(&w).is_none());
    assert!(uses(&w).is_empty());
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 1);
    let taken = hand.take(&mut w);
    assert!(taken.made.is_empty() && taken.selected.is_none());
    assert_eq!(curves(&w), before, "no point");
    w.act(Action::Undo);
    assert_eq!(levels(&w), Levels::default(), "and no step was added");
}

#[test]
fn a_curve_sample_after_a_channel_change_makes_no_edit() {
    let (mut w, _a) = open_photo();
    let before = curves(&w);
    let at = mid_pixel(&w, CurveChannel::Red);
    let mut hand = Hand::new();
    w.jobs.hold(JobKind::Sample);
    hand.press(&mut w, CurveChannel::Red, at, 300.0);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    // The button is still down, but the panel has picked another channel.
    hand.frame(&mut w, true, 300.0, CurveChannel::Green);
    assert!(uses(&w).is_empty(), "the press ended");
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 1);
    let taken = hand.take(&mut w);
    assert!(taken.made.is_empty() && taken.selected.is_none());
    assert_eq!(curves(&w), before, "no point on either channel");
    w.act(Action::Undo);
    assert_eq!(levels(&w), Levels::default(), "and no step was added");
}

#[test]
fn a_curve_eyedropper_sample_after_esc_makes_no_edit() {
    let (mut w, _a) = open_photo();
    let before = curves(&w);
    let purpose = SamplePurpose::Eyedropper(ToolKind::Curves, Eyedropper::Grey);
    let tool = begin(&mut w, purpose);
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, tool, purpose);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    w.act(Action::EndImageTools); // Esc
    assert!(uses(&w).is_empty());
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 1);
    assert_eq!(take_samples(&mut w), 0);
    assert_eq!(curves(&w), before, "no edit");
    w.act(Action::Undo);
    assert_eq!(levels(&w), Levels::default(), "and no step was added");
}

#[test]
fn a_curves_eyedropper_click_completes_after_release() {
    let (mut w, _a) = open_photo();
    let before = curves(&w);
    let purpose = SamplePurpose::Eyedropper(ToolKind::Curves, Eyedropper::Black);
    let tool = begin(&mut w, purpose);
    // The click is complete at the press: its sample is held back past the
    // release of the button, which is nothing to an eyedropper (S2-M3-R1).
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, tool, purpose);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    // A frame with the button up, as the window runs one after the release.
    let mut hand = Hand::new();
    hand.frame(&mut w, false, 300.0, CurveChannel::Master);
    assert_eq!(curves(&w), before, "nothing yet");
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 1);
    // Exactly one edit: black on each of R, G and B.
    assert_eq!(take_samples(&mut w), 1);
    let after = curves(&w);
    for curve in [&after.red, &after.green, &after.blue] {
        assert_eq!(curve.points[0][1], 0.0);
        assert!(curve.points[0][0] > 0.0);
    }
    assert_eq!(after.master, before.master);
    w.act(Action::Undo);
    assert_eq!(curves(&w), before, "one Undo is back to before the click");
    w.act(Action::Undo);
    assert_eq!(levels(&w), Levels::default(), "and the click was one step");
}

#[test]
fn the_button_of_the_eyedropper_in_use_ends_only_that_use() {
    // With the marker and a curve point live as well, `EndToolUse` of the
    // eyedropper leaves them (the window used to send `EndImageTools`).
    let (mut w, _a) = open_photo();
    let marker = begin(&mut w, MARKER);
    let purpose = SamplePurpose::Eyedropper(ToolKind::Curves, Eyedropper::Black);
    let eyedropper = begin(&mut w, purpose);
    assert_eq!(uses(&w).len(), 2);
    w.act(Action::EndToolUse(eyedropper));
    let left: Vec<ToolUse> = uses(&w).iter().map(|used| used.id).collect();
    assert_eq!(left, [marker]);
}
