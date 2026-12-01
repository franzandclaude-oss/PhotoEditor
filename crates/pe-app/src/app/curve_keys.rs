#![allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
//! B3: while the curve editor has the keyboard, the arrow keys (plain or
//! with Shift) move its point and never step the photo strip.
use super::review_input_order::common::World;
use super::*;

pub(super) struct Window {
    pub(super) ctx: egui::Context,
    pub(super) app: PhotoEditorApp,
    frame: eframe::Frame,
    pub(super) a: PathBuf,
    b: PathBuf,
    /// Holds back the worker's jobs, for the tests that choose when a
    /// sample comes.
    pub(super) jobs: std::sync::Arc<super::review_input_order::common::JobControl>,
    /// Holds back or fails the saves.
    pub(super) disk: std::sync::Arc<super::review_input_order::common::DiskControl>,
    /// The window's size in points.
    pub(super) size: egui::Vec2,
    /// What the last frame drew: each text with where it sat, and the
    /// centres of the circles (slider handles), for tests that point at
    /// what is on screen.
    pub(super) texts: Vec<(String, egui::Rect)>,
    pub(super) circles: Vec<egui::Pos2>,
    /// The app's settings folder.
    pub(super) config: PathBuf,
    /// Last: the folders go after the session has stopped.
    _root: tempfile::TempDir,
}

impl Window {
    /// A window with two scans in one folder, the first open.
    pub(super) fn new() -> Window {
        Window::with_scan("a.tif", pe_testkit::Chan::Rgb)
    }

    /// As [`Window::new`], the first scan named `name` and of `chan`.
    pub(super) fn with_scan(name: &str, chan: pe_testkit::Chan) -> Window {
        let mut w = World::new();
        let a = w.scan_in(&w.scans(), name, 40, 30, chan);
        let b = w.scan("b.tif", 40, 30);
        w.open(&a);
        Window::around(w, a, b)
    }

    /// A window with a generated raw negative of `channels` channels
    /// (160 x 128, a film border so Auto reads the base) open and already
    /// converted, and a second scan beside it (B12).
    pub(super) fn with_raw_negative(channels: u8) -> Window {
        let mut w = World::new();
        let spec = pe_testkit::NegSpec {
            border: [28; 4],
            channels,
            ..pe_testkit::NegSpec::new(160, 128, [0.3, 0.15, 0.056])
        };
        let a = w.scans().join("neg.tif");
        pe_testkit::negative_to_file(&spec, &a).unwrap();
        let b = w.scan("b.tif", 40, 30);
        w.open(&a);
        w.settle("Auto's answer", |w| {
            let view = w.session.view();
            view.photo
                .is_some_and(|p| p.state.doc().conversion.is_some() && p.working.is_none())
        });
        Window::around(w, a, b)
    }

    fn around(w: World, a: PathBuf, b: PathBuf) -> Window {
        let config = w.dirs().config;
        let ctx = egui::Context::default();
        let app = PhotoEditorApp {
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
        let mut window = Window {
            ctx,
            app,
            frame: eframe::Frame::_new_kittest(),
            a,
            b,
            jobs: w.jobs,
            disk: w.disk,
            size: egui::vec2(1280.0, 960.0),
            texts: Vec::new(),
            circles: Vec::new(),
            config,
            _root: w.root,
        };
        // The first frame draws the plot and lists the folder.
        window.run(Vec::new());
        // The worker lists the folder; frames run until it has answered.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while window.app.strip.scans().is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "the strip never listed"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            window.run(Vec::new());
        }
        window.run(Vec::new());
        window
    }

    pub(super) fn run(&mut self, events: Vec<egui::Event>) {
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size));
        input.events = events;
        let app = &mut self.app;
        let frame = &mut self.frame;
        let mut output = self.ctx.run_ui(input, |ui| {
            <PhotoEditorApp as eframe::App>::ui(app, ui, frame)
        });
        output.textures_delta.clear();
        self.texts.clear();
        self.circles.clear();
        for clipped in &output.shapes {
            note_shape(&clipped.shape, &mut self.texts, &mut self.circles);
        }
    }

    pub(super) fn press(&mut self, key: Key, shift: bool) {
        let modifiers = egui::Modifiers {
            shift,
            ..egui::Modifiers::default()
        };
        self.run(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
    }

    /// The open photo's path, and the scan being opened, if any.
    fn shown(&self) -> (PathBuf, Option<PathBuf>) {
        let view = self.app.session.view();
        let open = view.photo.as_ref().unwrap().state.scan_path.clone();
        (open, view.loading.map(|(path, _)| path.to_path_buf()))
    }

    fn first_point(&self) -> [f32; 2] {
        let view = self.app.session.view();
        view.photo.unwrap().state.doc().tone.curves.master.points[0]
    }

    /// The editor takes the keyboard with point 0 selected.
    fn focus_the_editor(&mut self) {
        let id = self.app.curves.plot_id.unwrap();
        self.app.curves.editor.selected = Some(0);
        self.ctx.memory_mut(|m| m.request_focus(id));
        self.run(Vec::new());
        assert_eq!(self.ctx.memory(|m| m.focused()), Some(id));
    }
}

/// Records each text drawn and each circle's centre, going into groups.
fn note_shape(
    shape: &egui::Shape,
    texts: &mut Vec<(String, egui::Rect)>,
    circles: &mut Vec<egui::Pos2>,
) {
    match shape {
        egui::Shape::Text(text) => {
            texts.push((text.galley.text().to_string(), text.visual_bounding_rect()))
        }
        egui::Shape::Circle(circle) => circles.push(circle.center),
        egui::Shape::Vec(all) => all.iter().for_each(|s| note_shape(s, texts, circles)),
        _ => {}
    }
}

#[test]
fn arrows_step_the_photo_when_nothing_has_the_keyboard() {
    let mut w = Window::new();
    w.press(Key::ArrowRight, false);
    assert_eq!(w.shown().1, Some(w.b.clone()), "the control: it steps");
}

#[test]
fn arrow_in_curve_editor_does_not_change_photo() {
    let mut w = Window::new();
    w.focus_the_editor();
    let start = w.first_point();
    for (key, shift) in [
        (Key::ArrowRight, false),
        (Key::ArrowRight, true),
        (Key::ArrowLeft, false),
        (Key::ArrowLeft, true),
        (Key::ArrowRight, true),
    ] {
        w.press(key, shift);
        assert_eq!(
            w.shown(),
            (w.a.clone(), None),
            "{key:?} (shift {shift}) stepped the photo"
        );
    }
    // The keys went to the point instead: +1, +10, -1, -10 (back to 0), +10 steps from where it started.
    let point = w.first_point();
    assert_eq!(start, [0.0, 0.0]);
    assert!((point[0] - 10.0 / 255.0).abs() < 1e-6, "{point:?}");
    assert_eq!(w.app.curves.editor.selected, Some(0), "still selected");
}

#[test]
fn the_editor_gives_the_keyboard_back_when_nothing_is_selected() {
    let mut w = Window::new();
    w.focus_the_editor();
    w.app.curves.editor.selected = None;
    w.run(Vec::new());
    assert_eq!(w.ctx.memory(|m| m.focused()), None);
    w.press(Key::ArrowRight, false);
    assert_eq!(w.shown().1, Some(w.b.clone()), "the strip steps again");
}

impl Window {
    pub(super) fn pointer(&mut self, pos: egui::Pos2, pressed: Option<bool>) {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            });
        }
        self.run(events);
    }
}

/// A press on a point, held still, then released, with the real pointer
/// events: the plot takes the keyboard, the point is selected, and nothing
/// is edited (no undo step).
#[test]
fn a_press_held_still_takes_the_keyboard_and_edits_nothing() {
    let mut w = Window::new();
    let before = (**w.app.session.view().photo.unwrap().state.doc()).clone();
    let rect = w.app.curves.plot_rect.unwrap();
    let on_point = rect.left_bottom();
    w.pointer(on_point, None);
    w.pointer(on_point, Some(true));
    assert_eq!(w.app.curves.editor.selected, Some(0));
    assert_eq!(
        w.ctx.memory(|m| m.focused()),
        w.app.curves.plot_id,
        "the press gave the plot the keyboard"
    );
    w.run(Vec::new());
    w.run(Vec::new());
    w.pointer(on_point, Some(false));
    w.run(Vec::new());
    assert_eq!(w.app.curves.editor.selected, Some(0), "still selected");
    assert_eq!(**w.app.session.view().photo.unwrap().state.doc(), before);
    assert_eq!(w.shown(), (w.a.clone(), None));
    // And the arrows now go to the point.
    w.press(Key::ArrowRight, false);
    assert_eq!(w.shown(), (w.a.clone(), None));
    assert!((w.first_point()[0] - 1.0 / 255.0).abs() < 1e-6);
}

/// A click on empty space adds a point, and one pointer held still leaves
/// it where it was made: on the curve.
#[test]
fn a_click_that_adds_a_point_leaves_it_on_the_curve() {
    let mut w = Window::new();
    let rect = w.app.curves.plot_rect.unwrap();
    let at = rect.left_bottom() + egui::vec2(rect.width() * 0.75, -rect.height() * 0.2);
    w.pointer(at, None);
    w.pointer(at, Some(true));
    w.run(Vec::new());
    w.run(Vec::new());
    w.pointer(at, Some(false));
    let view = w.app.session.view();
    let points = view
        .photo
        .unwrap()
        .state
        .doc()
        .tone
        .curves
        .master
        .points
        .clone();
    assert_eq!(points.len(), 3);
    assert!(
        (points[1][1] - points[1][0]).abs() < 1e-6,
        "on the line y = x: {points:?}"
    );
}

/// A number typed into the Input field and committed with Enter hands the
/// keyboard back to the plot, where the selected point is, so the arrows
/// nudge the point and never step the photo (B3).
#[test]
fn after_a_number_is_typed_the_arrows_still_do_not_change_photo() {
    let mut w = Window::new();
    let rect = w.app.curves.plot_rect.unwrap();
    // Select the first point by a click, then go to the Input field.
    w.pointer(rect.left_bottom(), None);
    w.pointer(rect.left_bottom(), Some(true));
    w.pointer(rect.left_bottom(), Some(false));
    let field = w.app.curves.input_field.unwrap();
    w.ctx.memory_mut(|m| m.request_focus(field));
    w.run(Vec::new());
    w.run(vec![egui::Event::Text("120".into())]);
    w.press(Key::Enter, false);
    w.run(Vec::new());
    assert_eq!(w.app.curves.editor.selected, Some(0));
    let typed = w.first_point();
    assert!((typed[0] - 120.0 / 255.0).abs() < 1e-5, "{typed:?}");
    assert_eq!(w.ctx.memory(|m| m.focused()), w.app.curves.plot_id);
    w.press(Key::ArrowRight, false);
    assert_eq!(w.shown(), (w.a.clone(), None), "the photo did not step");
}

/// Esc clears the keyboard focus: the point is no longer selected, so the
/// arrow keys step the photo again.
#[test]
fn after_escape_the_arrows_step_the_photo_and_no_point_is_selected() {
    let mut w = Window::new();
    w.focus_the_editor();
    w.press(Key::Escape, false);
    w.run(Vec::new());
    assert_eq!(w.app.curves.editor.selected, None);
    w.press(Key::ArrowRight, false);
    assert_eq!(w.shown().1, Some(w.b.clone()));
}

impl Window {
    /// A real mouse click (hover, press, release) at `at`.
    pub(super) fn click(&mut self, at: egui::Pos2) {
        self.pointer(at, None);
        self.pointer(at, Some(true));
        self.pointer(at, Some(false));
    }

    /// Types `text` into whatever has the keyboard, then presses Enter.
    pub(super) fn type_and_enter(&mut self, text: &str) {
        self.run(vec![egui::Event::Text(text.into())]);
        self.press(Key::Enter, false);
        self.run(Vec::new());
    }
}

/// The PC hand check of Task 13 step 5: a real mouse click on the Input
/// field, with a point selected, keeps the point selected and puts the
/// field into typing, so a number typed and Enter move the point.
#[test]
fn a_click_on_the_input_field_keeps_the_point_and_takes_the_number() {
    let mut w = Window::new();
    let rect = w.app.curves.plot_rect.unwrap();
    w.click(rect.left_bottom());
    assert_eq!(w.app.curves.editor.selected, Some(0));
    // A frame with the fields drawn, so the click finds them where they are.
    w.run(Vec::new());
    let field = w.app.curves.input_rect.unwrap().center();
    w.click(field);
    assert_eq!(w.app.curves.editor.selected, Some(0), "still selected");
    assert_eq!(
        w.ctx.memory(|m| m.focused()),
        w.app.curves.input_field,
        "the field has the keyboard"
    );
    w.run(Vec::new());
    w.type_and_enter("120");
    let typed = w.first_point();
    assert!((typed[0] - 120.0 / 255.0).abs() < 1e-5, "{typed:?}");
    assert_eq!(w.app.curves.editor.selected, Some(0));
    assert_eq!(w.ctx.memory(|m| m.focused()), w.app.curves.plot_id);
    w.press(Key::ArrowRight, false);
    assert_eq!(w.shown(), (w.a.clone(), None), "the photo did not step");
}

/// Tab from the plot, with a point selected, goes to the Input field (not
/// past the fields to Reset).
#[test]
fn tab_from_the_plot_goes_to_the_input_field() {
    let mut w = Window::new();
    w.focus_the_editor();
    w.press(Key::Tab, false);
    assert_eq!(w.app.curves.editor.selected, Some(0), "still selected");
    assert_eq!(
        w.ctx.memory(|m| m.focused()),
        w.app.curves.input_field,
        "Tab went to the Input field"
    );
    w.run(Vec::new());
    w.type_and_enter("120");
    let typed = w.first_point();
    assert!((typed[0] - 120.0 / 255.0).abs() < 1e-5, "{typed:?}");
}

/// A click away from the panel still lets the selection go (decision 110).
#[test]
fn a_click_away_from_the_panel_drops_the_selection() {
    let mut w = Window::new();
    w.focus_the_editor();
    w.click(egui::pos2(640.0, 430.0));
    w.run(Vec::new());
    assert_eq!(w.app.curves.editor.selected, None);
}

/// A settings window has the keys: the arrows don't step the photo, and
/// Esc closes the window (Task 18).
#[test]
fn a_settings_window_keeps_the_arrows_and_esc_closes_it() {
    let mut w = Window::new();
    let open = w.shown().0;
    w.app.settings.open_save_for_test(&open);
    w.run(Vec::new());
    w.press(Key::ArrowRight, false);
    assert_eq!(w.shown().1, None, "the photo stepped under the window");
    assert!(w.app.settings.any_open());
    w.press(Key::Escape, false);
    assert!(!w.app.settings.any_open(), "Esc left it open");
    w.press(Key::ArrowRight, false);
    assert_eq!(w.shown().1, Some(w.b.clone()), "the control: it steps");
}

/// Esc belongs to a settings window only while the keyboard is free or in
/// its own name field: with another widget holding it, the window stays.
#[test]
fn esc_leaves_a_settings_window_open_while_another_field_has_the_keyboard() {
    let mut w = Window::new();
    let open = w.shown().0;
    w.app.settings.open_save_for_test(&open);
    w.run(Vec::new());
    // Another widget has the keyboard.
    w.focus_the_editor();
    w.press(Key::Escape, false);
    assert!(
        w.app.settings.any_open(),
        "Esc closed it from another field"
    );
}

/// C-1: a number typed (not committed) for one curve point is not put on
/// the next point clicked.
#[test]
fn a_typed_output_is_not_put_on_the_next_point_clicked() {
    let mut w = Window::new();
    let s = |v: f32| v / 255.0;
    let set = vec![
        [0.0, 0.0],
        [s(64.0), s(128.0)],
        [s(192.0), s(128.0)],
        [1.0, 1.0],
    ];
    let pts = set.clone();
    w.app.session.act(
        Action::Edit(Box::new(move |d: &mut EditDoc| {
            d.tone.curves.master.points = pts
        })),
        Instant::now(),
    );
    w.run(Vec::new());
    w.run(Vec::new());
    let rect = w.app.curves.plot_rect.unwrap();
    let at = |p: [f32; 2]| {
        egui::pos2(
            rect.left() + p[0] * rect.width(),
            rect.bottom() - p[1] * rect.height(),
        )
    };
    w.click(at(set[1]));
    w.run(Vec::new());
    assert_eq!(w.app.curves.editor.selected, Some(1));
    w.press(Key::Tab, false);
    w.run(Vec::new());
    w.press(Key::Tab, false);
    w.run(Vec::new()); // the Output field
    w.run(vec![egui::Event::Text("200".into())]);
    w.run(Vec::new());
    w.click(at(set[2]));
    w.run(Vec::new());
    let after = w
        .app
        .session
        .view()
        .photo
        .unwrap()
        .state
        .doc()
        .tone
        .curves
        .master
        .points
        .clone();
    assert_eq!(
        after[2], set[2],
        "point B was changed by the number typed for A"
    );
}

/// C-2 (decision 99): Esc that gives up a typed number leaves the
/// eyedropper in use (egui clears the focus before `ui` runs, so the app
/// must remember that a text field had the keyboard).
#[test]
fn esc_that_cancels_a_typed_number_leaves_the_eyedropper_in_use() {
    let mut w = Window::new();
    let rect = w.app.curves.plot_rect.unwrap();
    w.click(rect.left_bottom());
    w.run(Vec::new());
    let field = w.app.curves.input_rect.unwrap().center();
    w.click(field);
    w.run(Vec::new());
    assert!(
        w.ctx.egui_wants_keyboard_input(),
        "the field has the keyboard"
    );
    let purpose = SamplePurpose::Eyedropper(ToolKind::Curves, Eyedropper::Black);
    w.app
        .session
        .act(Action::BeginToolUse(purpose), Instant::now());
    w.run(vec![egui::Event::Text("120".into())]);
    w.press(Key::Escape, false);
    w.run(Vec::new());
    let view = w.app.session.view();
    let photo = view.photo.unwrap();
    assert_eq!(photo.state.doc().tone.curves.master.points[0], [0.0, 0.0]);
    assert!(
        crate::tools::eyedropper_in_use(&photo.tool_uses).is_some(),
        "Esc in a number field put the eyedropper down (decision 99 says it must not)"
    );
}
