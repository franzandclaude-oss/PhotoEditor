#![allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
use super::*;
#[path = "../../tests/common/mod.rs"]
pub(super) mod common;
use crate::test_support::wait_until;
use crate::tools::{SamplePurpose, ToolUse};
use crate::worker::JobKind;
use common::World;

#[test]
fn escape_in_the_reply_frame_cancels_the_sample_before_editing() {
    let mut w = World::new();
    let scan = w.scan("escape.tif", 40, 30);
    w.open(&scan);
    let before = (**w.state().doc()).clone();
    let purpose = SamplePurpose::Eyedropper(ToolKind::Levels, Eyedropper::Black);
    w.act(Action::BeginToolUse(purpose));
    let used: ToolUse = w.session.view().photo.as_ref().unwrap().tool_uses[0].id;
    w.jobs.hold(JobKind::Sample);
    w.act(Action::Sample {
        tool_use: used,
        purpose,
        level: 0,
        at: [20, 15],
    });
    w.settle("sample to reach the gate", |w| {
        w.jobs.waiting(JobKind::Sample) > 0
    });
    w.jobs.release(JobKind::Sample);
    // Do not pump: the actual window will pump the queued result in the
    // very frame that receives Escape.
    wait_until("sample to be queued for the window", || {
        w.session.worker().results_waiting() > 0
    });

    let ctx = egui::Context::default();
    let mut app = PhotoEditorApp {
        session: w.session,
        viewer: Viewer::new(ctx.clone(), 16 << 20),
        dismissed: Vec::new(),
        may_close: false,
        display: DisplayProfileState::new(),
        version_dialog: None,
        strip: Strip::default(),
        export_window: None,
        export_window_reply: None,
        was_focused: true,
        was_saving: false,
        debug: None,
        levels_panel: ToolPanel {
            title: "Levels",
            open: true,
        },
        balance_panel: ToolPanel {
            title: "Colour Balance",
            open: false,
        },
        saturation_panel: ToolPanel {
            title: "Saturation & Vibrance",
            open: false,
        },
        bw_panel: ToolPanel {
            title: "Black & White",
            open: false,
        },
        toning_panel: ToolPanel {
            title: "Toning",
            open: false,
        },
        levels_pick: LevelsChannelPick::Master,
        curves: CurvesPanel::default(),
        drag: DragDriver::default(),
        clip: ClippingControl::default(),
        eyedropper_note: None,
        curve_tools: CurveTools::default(),
        settings: Default::default(),
        held_key: crate::before_after::HeldKey::default(),
        text_had_keyboard: false,
        reveal: None,
        trim_held: None,
        film_setup_open: false,
        conversion_panel: ToolPanel {
            title: crate::panels::conversion::TITLE,
            open: true,
        },
    };
    let mut frame = eframe::Frame::_new_kittest();
    let mut input = egui::RawInput::default();
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(1280.0, 860.0),
    ));
    input.events.push(egui::Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    });
    let mut output = ctx.run_ui(input, |ui| {
        <PhotoEditorApp as eframe::App>::ui(&mut app, ui, &mut frame)
    });
    // The headless test deliberately has no painter to apply these.
    output.textures_delta.clear();
    let photo = app.session.view().photo.unwrap();
    eprintln!(
        "sample results taken = {}; black before = {}; black after Escape frame = {}",
        app.session.sample_results(),
        before.tone.levels.red.in_black,
        photo.state.doc().tone.levels.red.in_black
    );
    assert!(photo.tool_uses.is_empty(), "Escape should end the tool");
    assert_eq!(
        **photo.state.doc(),
        before,
        "the real window applied a pending sample before processing Escape"
    );
}
