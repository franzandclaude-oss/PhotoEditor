//! The conversion eyedroppers through a real `Session` and the real
//! worker (stage 3, Task 11): the film base reaches the border outside the
//! trim, the picture is refused, and a late reply never makes an edit
//! (the rules of stage 2's image tools, S2-M3 and S2-M3-R1).

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use pe_app::session::{Action, Effect, Refusal};
use pe_app::tools::{
    ConversionDropper, CurveTools, NOT_BORDER, SamplePurpose, ToolUse, take_samples as take_now,
};
use pe_app::worker::JobKind;
use pe_engine::{BaseFrom, Conversion, EditDoc, Trim};

const BASE: SamplePurpose = SamplePurpose::Conversion(ConversionDropper::Base);
const BLACK: SamplePurpose = SamplePurpose::Conversion(ConversionDropper::Black);
const WHITE: SamplePurpose = SamplePurpose::Conversion(ConversionDropper::White);
const FILM_BASE: [f32; 3] = [0.3, 0.15, 0.056];

/// A 160 x 128 raw negative with a 28 pixel film border, open and
/// converted.
fn open_negative() -> World {
    let mut w = World::new();
    let spec = pe_testkit::NegSpec {
        border: [28; 4],
        ..pe_testkit::NegSpec::new(160, 128, FILM_BASE)
    };
    let path = w.scans().join("neg.tif");
    pe_testkit::negative_to_file(&spec, &path).unwrap();
    w.open(&path);
    w.settle("Auto's answer", |w| {
        let view = w.session.view();
        view.photo
            .is_some_and(|p| p.state.doc().conversion.is_some() && p.working.is_none())
    });
    w
}

fn conversion(w: &World) -> Conversion {
    w.state().doc().conversion.clone().unwrap()
}

fn uses(w: &World) -> Vec<(ToolUse, SamplePurpose)> {
    w.session
        .view()
        .photo
        .map(|p| p.tool_uses.iter().map(|u| (u.id, u.purpose)).collect())
        .unwrap_or_default()
}

fn begin(w: &mut World, purpose: SamplePurpose) -> ToolUse {
    w.act(Action::BeginToolUse(purpose));
    uses(w)
        .into_iter()
        .find(|(_, p)| *p == purpose)
        .unwrap_or_else(|| panic!("{purpose:?} did not begin"))
        .0
}

/// A press at the level-0 source pixel `at`.
fn ask(w: &mut World, tool_use: ToolUse, purpose: SamplePurpose, at: [u32; 2]) {
    w.act(Action::Sample {
        tool_use,
        purpose,
        level: 0,
        at,
    });
}

fn wait_replies(w: &mut World, n: u64) {
    w.settle("a sample's reply", |w| w.session.sample_results() >= n);
}

/// What the window does with the replies that came (its own code).
fn take(w: &mut World) {
    take_now(
        &mut w.session,
        &mut w.effects,
        w.now,
        &mut CurveTools::default(),
    );
}

fn sampled(w: &World) -> usize {
    w.effects
        .iter()
        .filter(|e| matches!(e, Effect::Sampled { .. }))
        .count()
}

/// One whole click: arm, press, wait for the reply, take it. Gives what
/// the top bar says, if anything.
fn click(w: &mut World, purpose: SamplePurpose, at: [u32; 2]) -> Option<Refusal> {
    let results = w.session.sample_results();
    let tool = begin(w, purpose);
    ask(w, tool, purpose, at);
    wait_replies(w, results + 1);
    take(w);
    w.session.view().refusal
}

fn near(a: [f32; 3], b: [f32; 3], tolerance: f32) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tolerance * y)
}

fn set_conversion_base_elsewhere(w: &mut World) {
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        let c = doc.conversion.as_mut().unwrap();
        c.base = [0.9, 0.9, 0.9];
        c.base_from = BaseFrom::Default;
        c.make_valid();
    })));
}

#[test]
fn the_base_eyedropper_reaches_the_border_outside_the_trim() {
    for turns in 0..4u8 {
        let mut w = open_negative();
        set_conversion_base_elsewhere(&mut w);
        // A trim that cuts the border away.
        let trim = Trim {
            x0: 40,
            y0: 40,
            x1: 120,
            y1: 110,
        };
        w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
            doc.geometry.trim = Some(trim);
            doc.geometry.quarter_turns = turns;
        })));
        // The border, in level 0 source pixels (unturned): its left edge.
        let said = click(&mut w, BASE, [8, 60]);
        assert_eq!(said, None, "turn {turns}");
        let c = conversion(&w);
        assert_eq!(c.base_from, BaseFrom::Picked, "turn {turns}");
        assert!(near(c.base, FILM_BASE, 0.03), "turn {turns}: {:?}", c.base);
        let doc = w.state().doc();
        assert_eq!(doc.geometry.trim, Some(trim), "the trim never changes");
        assert_eq!(doc.geometry.quarter_turns, turns);
    }
}

#[test]
fn the_base_eyedropper_refuses_the_picture() {
    let mut w = open_negative();
    let mut refused = 0;
    for y in (40..90).step_by(10) {
        for x in (40..120).step_by(10) {
            let before = (**w.state().doc()).clone();
            let said = click(&mut w, BASE, [x, y]);
            if said == Some(Refusal::Dropper(NOT_BORDER)) {
                refused += 1;
                assert_eq!(**w.state().doc(), before, "nothing changed at {x},{y}");
            }
        }
    }
    assert!(refused > 0, "some of the picture is darker than its median");
}

#[test]
fn a_base_sample_after_a_switch_makes_no_edit() {
    let mut w = open_negative();
    set_conversion_base_elsewhere(&mut w);
    let tool = begin(&mut w, BASE);
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, tool, BASE, [8, 60]);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    w.act(Action::AddVersion("second".into()));
    assert!(uses(&w).is_empty(), "the switch ended the use");
    let before = (**w.state().doc()).clone();
    w.jobs.release(JobKind::Sample);
    w.pump_for(300);
    take(&mut w);
    assert_eq!(**w.state().doc(), before, "the late sample made no edit");
    assert_eq!(sampled(&w), 0);
}

#[test]
fn a_base_eyedropper_click_completes_after_release() {
    let mut w = open_negative();
    set_conversion_base_elsewhere(&mut w);
    let before = conversion(&w);
    let tool = begin(&mut w, BASE);
    w.jobs.hold(JobKind::Sample);
    ask(&mut w, tool, BASE, [8, 60]);
    w.settle("the sample to start", |w| {
        w.jobs.waiting(JobKind::Sample) == 1
    });
    w.pump_for(30);
    assert_eq!(conversion(&w), before, "nothing yet");
    w.jobs.release(JobKind::Sample);
    wait_replies(&mut w, 1);
    take(&mut w);
    assert_eq!(conversion(&w).base_from, BaseFrom::Picked);
    // The pick is done: the use ended, so the trimmed view comes back.
    assert!(uses(&w).is_empty());
    // One undo step.
    w.act(Action::Undo);
    assert_eq!(conversion(&w), before);
}

#[test]
fn the_eyedroppers_are_off_while_auto_works() {
    let mut w = open_negative();
    // One armed when Auto is pressed is put down.
    let _tool = begin(&mut w, BLACK);
    w.jobs.hold(JobKind::Auto);
    w.act(Action::AutoAgain);
    assert!(
        uses(&w)
            .iter()
            .all(|(_, p)| !matches!(p, SamplePurpose::Conversion(_))),
        "Auto put the eyedropper down"
    );
    // None can be armed while it works.
    for purpose in [BASE, BLACK, WHITE] {
        w.act(Action::BeginToolUse(purpose));
        assert!(uses(&w).is_empty(), "{purpose:?} armed during Auto");
    }
    assert_eq!(w.session.view().refusal, Some(Refusal::Working));
    w.jobs.release(JobKind::Auto);
}

#[test]
fn a_black_or_white_click_is_one_undo_step_or_is_turned_down() {
    let mut w = open_negative();
    let start = conversion(&w);
    for purpose in [BLACK, WHITE] {
        let mut made = 0;
        for y in (40..90).step_by(25) {
            for x in (40..120).step_by(20) {
                let before = conversion(&w);
                // Yesterday's news is gone before the click.
                w.act(Action::EndImageTools);
                assert_eq!(w.session.view().refusal, None);
                let said = click(&mut w, purpose, [x, y]);
                let after = conversion(&w);
                assert!(
                    after.validate().is_ok(),
                    "{purpose:?} at {x},{y}: {after:?}"
                );
                if after != before {
                    made += 1;
                    w.act(Action::Undo);
                    assert_eq!(conversion(&w), before, "one Undo takes it back");
                } else {
                    assert!(
                        matches!(said, Some(Refusal::Dropper(_))),
                        "{purpose:?} at {x},{y} changed nothing and said nothing: {said:?}"
                    );
                }
            }
        }
        assert!(made > 0, "{purpose:?} set something somewhere");
    }
    assert_eq!(conversion(&w), start, "every pick was undone");
}

/// A photo that opens with its conversion saved has had no Auto this
/// opening: the border's median is worked out once, on the first base
/// click, and kept.
#[test]
fn the_median_is_worked_out_once_for_a_photo_opened_with_a_saved_conversion() {
    let mut w = open_negative();
    let path = w.state().scan_path.clone();
    w.save();
    w.restart();
    w.open(&path);
    assert!(w.state().doc().conversion.is_some(), "it came back saved");
    assert_eq!(w.session.worker().medians_worked_out(), 0);
    for _ in 0..3 {
        click(&mut w, BASE, [8, 60]);
    }
    assert_eq!(
        w.session.worker().medians_worked_out(),
        1,
        "once, then kept"
    );
}

/// Task 12: the median is of the measured area, which is the trim when
/// there is one, so a median kept for an older trim is not reused for a
/// new one.
#[test]
fn a_median_from_an_older_trim_is_not_reused() {
    let mut w = open_negative();
    let path = w.state().scan_path.clone();
    w.save();
    w.restart();
    w.open(&path);
    assert_eq!(w.session.worker().medians_worked_out(), 0);
    click(&mut w, BASE, [8, 60]);
    click(&mut w, BASE, [8, 60]);
    assert_eq!(
        w.session.worker().medians_worked_out(),
        1,
        "once, then kept"
    );
    let trim = Trim {
        x0: 20,
        y0: 16,
        x1: 130,
        y1: 100,
    };
    w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
        doc.geometry.trim = Some(trim)
    })));
    click(&mut w, BASE, [8, 60]);
    assert_eq!(
        w.session.worker().medians_worked_out(),
        2,
        "the trim changed: worked out again"
    );
    click(&mut w, BASE, [8, 60]);
    assert_eq!(
        w.session.worker().medians_worked_out(),
        2,
        "kept for the new trim"
    );
}

/// Task 12: the trim tool is not offered on a scan with a side under 64,
/// and is on one with both sides 64 or more.
#[test]
fn no_trim_tool_on_a_scan_under_64() {
    for (w_px, h_px, offered) in [(60, 50, false), (200, 63, false), (64, 64, true)] {
        let mut w = World::new();
        let spec = pe_testkit::NegSpec {
            border: [6; 4],
            ..pe_testkit::NegSpec::new(w_px, h_px, FILM_BASE)
        };
        let path = w.scans().join("small.tif");
        pe_testkit::negative_to_file(&spec, &path).unwrap();
        w.open(&path);
        w.settle("the photo and Auto", |w| {
            let view = w.session.view();
            view.photo.is_some_and(|p| p.working.is_none())
        });
        w.act(Action::BeginToolUse(SamplePurpose::Trim));
        let began = uses(&w).iter().any(|(_, p)| *p == SamplePurpose::Trim);
        assert_eq!(began, offered, "{w_px} x {h_px}");
        assert!(w.state().doc().geometry.trim.is_none());
    }
}

/// Task 12: another tool, an Undo or a switch puts the trim tool down, and
/// it is one choice with the eyedroppers.
#[test]
fn the_trim_tool_is_one_choice_with_the_eyedroppers() {
    let mut w = open_negative();
    begin(&mut w, SamplePurpose::Trim);
    begin(&mut w, BLACK);
    assert!(
        uses(&w).iter().all(|(_, p)| *p != SamplePurpose::Trim),
        "an eyedropper put it down"
    );
    begin(&mut w, SamplePurpose::Trim);
    assert!(uses(&w).iter().all(|(_, p)| *p != BLACK));
    w.act(Action::Undo);
    assert!(uses(&w).is_empty(), "Undo put it down");
}

/// A press whose sample can't be taken (a level the scan hasn't) says so;
/// it used to leave the eyedropper armed and silent. (The base pick always
/// reads level 0, so only Black and White can be made to fail this way; the
/// failure reply is the same code.)
#[test]
fn a_sample_that_cant_be_taken_says_so() {
    for purpose in [BLACK, WHITE] {
        let mut w = open_negative();
        let results = w.session.sample_results();
        let tool = begin(&mut w, purpose);
        w.act(Action::Sample {
            tool_use: tool,
            purpose,
            level: 99,
            at: [8, 60],
        });
        wait_replies(&mut w, results + 1);
        take(&mut w);
        assert_eq!(
            w.session.view().refusal,
            Some(Refusal::Dropper(pe_app::tools::CANT_READ)),
            "{purpose:?}"
        );
    }
}

/// The thin-border case from the PC hand check (Task 12, Soup scan, border
/// about 3 screen pixels): a Film base pick on every pixel across the
/// border and into the picture either sets the base or says why not. None
/// ends without a word.
#[test]
fn a_base_pick_across_a_thin_border_never_ends_silently() {
    let mut w = World::new();
    let spec = pe_testkit::NegSpec {
        border: [3; 4],
        ..pe_testkit::NegSpec::new(160, 128, FILM_BASE)
    };
    let path = w.scans().join("thin.tif");
    pe_testkit::negative_to_file(&spec, &path).unwrap();
    w.open(&path);
    w.settle("Auto's answer", |w| {
        let view = w.session.view();
        view.photo
            .is_some_and(|p| p.state.doc().conversion.is_some() && p.working.is_none())
    });
    let (mut set, mut said_no) = (0, 0);
    // Along the left edge row, and down the top edge column, from the
    // outside to 12 pixels in.
    let points: Vec<[u32; 2]> = (0..12u32)
        .map(|x| [x, 64])
        .chain((0..12u32).map(|y| [80, y]))
        .collect();
    for at in points {
        let before = conversion(&w);
        w.act(Action::EndImageTools);
        let said = click(&mut w, BASE, at);
        let after = conversion(&w);
        assert!(after.validate().is_ok(), "{at:?}: {after:?}");
        if after != before {
            set += 1;
            w.act(Action::Undo);
        } else {
            assert!(
                matches!(said, Some(Refusal::Dropper(_))),
                "a base pick at {at:?} changed nothing and said nothing: {said:?}"
            );
            said_no += 1;
        }
    }
    eprintln!("thin border: {set} picks set the base, {said_no} said why not");
    assert!(set + said_no == 24);
}
