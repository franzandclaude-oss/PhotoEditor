#![allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
//! B3: while the curve editor has the keyboard, the arrow keys (plain or
//! with Shift) move its point and never step the photo strip.
use super::review_input_order::common::World;
use super::*;

struct Window {
    ctx: egui::Context,
    app: PhotoEditorApp,
    frame: eframe::Frame,
    a: PathBuf,
    b: PathBuf,
}

impl Window {
    /// A window with two scans in one folder, the first open.
    fn new() -> Window {
        let mut w = World::new();
        let a = w.scan("a.tif", 40, 30);
        let b = w.scan("b.tif", 40, 30);
        w.open(&a);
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
            levels_pick: LevelsChannelPick::Master,
            curves: CurvesPanel::default(),
            drag: DragDriver::default(),
            clip: ClippingControl::default(),
            eyedropper_note: None,
        };
        let mut window = Window {
            ctx,
            app,
            frame: eframe::Frame::_new_kittest(),
            a,
            b,
        };
        // The first frame draws the plot and lists the folder.
        window.run(Vec::new());
        window
    }

    fn run(&mut self, events: Vec<egui::Event>) {
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 860.0),
        ));
        input.events = events;
        let app = &mut self.app;
        let frame = &mut self.frame;
        let mut output = self.ctx.run_ui(input, |ui| {
            <PhotoEditorApp as eframe::App>::ui(app, ui, frame)
        });
        output.textures_delta.clear();
    }

    fn press(&mut self, key: Key, shift: bool) {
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
    // The keys went to the point instead: +1, +10, -1, -10 (stopped at
    // the left edge), +10 steps from where it started.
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
