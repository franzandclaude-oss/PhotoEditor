//! The window: a thin shell over [`Session`]. It turns the toolbar, the
//! keyboard, dropped files and the window's close button into actions,
//! pumps the session every frame, and draws what the session's view says,
//! with the photo itself drawn by the [`Viewer`] (plan, Task 13b).

use crate::dirs::app_dirs;
use crate::disk_writer::DiskWriter;
use crate::display_profile::{
    DisplayProfileState, MonitorId, RECHECK, current_monitor, profile_source,
};
use crate::notices::{SOUPED_TEXT, notice_text};
use crate::panels::banners::{Answer, answers};
use crate::photo_state::{DiskStore, EditsStore};
use crate::save_queue::SaveQueue;
use crate::session::{Action, CloseStep, Effect, Refusal, Session};
use crate::shortcuts::{Command, take_commands};
use crate::view::gpu_tiles::texture_budget;
use crate::view::viewer::{BACKGROUND, Viewer};
use crate::worker::{Job, Worker};
use eframe::egui::{self, Align2, RichText, ViewportCommand};
use pe_color::IccProfile;
use pe_engine::{EditDoc, ScanMemory, TileCache, cache_budget, scan_budget};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// When something is under way (a load, a save, an autosave's wait), the
/// window looks again this often even if nothing asks it to.
const POLL: Duration = Duration::from_millis(100);

/// Assumed when the system will not say how much memory it has.
const FALLBACK_RAM: u64 = 8 * 1024 * 1024 * 1024;

pub struct PhotoEditorApp {
    session: Session,
    viewer: Viewer,
    /// Banners the user has closed, by their text.
    dismissed: Vec<String>,
    /// The session has said the window may close.
    may_close: bool,
    /// The colour profile of the screen the window is on (Task 13c).
    display: DisplayProfileState,
}

/// The computer's memory, in bytes.
fn total_ram() -> u64 {
    use sysinfo::{MemoryRefreshKind, RefreshKind, System};
    System::new_with_specifics(
        RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
    )
    .map(|system| system.total_memory())
    .ok()
    .filter(|&bytes| bytes > 0)
    .unwrap_or(FALLBACK_RAM)
}

fn is_tiff(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff"))
}

fn refusal_text(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Frozen => "Another photo is being opened. Wait for it to finish.",
        Refusal::NeedsDecision => "This photo's edits need an answer first.",
        Refusal::CarriedHeld => "Unsaved changes are being held. Try again or discard them first.",
        Refusal::NotNow => "That can't be done right now.",
        Refusal::TooLarge => "That would make the edits too large to save. Nothing was changed.",
    }
}

/// What a command asks of the session, if anything. The view's own
/// commands (zoom, fit, open) return `None`.
fn action_for(command: Command) -> Option<Action> {
    match command {
        Command::RotateCw => Some(Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.geometry = doc.geometry.rotate_cw();
        }))),
        Command::RotateCcw => Some(Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.geometry = doc.geometry.rotate_ccw();
        }))),
        Command::Undo => Some(Action::Undo),
        Command::Redo => Some(Action::Redo),
        Command::Open
        | Command::Fit
        | Command::ActualPixels
        | Command::ZoomIn
        | Command::ZoomOut => None,
    }
}

impl PhotoEditorApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ram = total_ram();
        let cache = Arc::new(TileCache::new(cache_budget(ram)));
        let mem = ScanMemory::new(scan_budget(ram));
        let dirs = app_dirs();
        let wake_worker = cc.egui_ctx.clone();
        let worker = Worker::new(
            Arc::clone(&cache),
            Arc::clone(&mem),
            Arc::new(DiskStore) as Arc<dyn EditsStore>,
            dirs.clone(),
            move || wake_worker.request_repaint(),
        );
        let wake_queue = cc.egui_ctx.clone();
        let queue = SaveQueue::new(DiskWriter::new(), move || wake_queue.request_repaint());
        PhotoEditorApp {
            session: Session::new(worker, queue, cache, mem, dirs),
            viewer: Viewer::new(cc.egui_ctx.clone(), texture_budget(ram)),
            dismissed: Vec::new(),
            may_close: false,
            display: DisplayProfileState::new(),
        }
    }

    /// Opens `path`, as if it had been chosen in the Open dialog.
    pub fn open(&mut self, path: PathBuf) {
        let _ = self.session.act(Action::Open(path), Instant::now());
    }

    fn act(&mut self, action: Action, effects: &mut Vec<Effect>) {
        effects.extend(self.session.act(action, Instant::now()));
    }

    fn open_dialog(&mut self, effects: &mut Vec<Effect>) {
        let picked = rfd::FileDialog::new()
            .set_title("Open a scan")
            .add_filter("TIFF scans", &["tif", "tiff"])
            .pick_file();
        if let Some(path) = picked {
            self.act(Action::Open(path), effects);
        }
    }

    /// Asks the worker for the screen's colour profile when it is due: on
    /// the first frame, when the window moves to another screen, and once a
    /// second while focused. Nothing here reads a file (M4).
    fn check_display(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let monitor = current_monitor(frame);
        let focused = ctx.input(|i| i.focused);
        if let Some(monitor) = self.display.tick(Instant::now(), monitor, focused) {
            let source = profile_source(frame, monitor);
            self.session
                .worker()
                .submit(Job::DisplayProfile { monitor, source });
        }
        if focused {
            // A profile changed in the system's settings sends the window
            // no event, so it looks again anyway.
            ctx.request_repaint_after(RECHECK);
        }
    }

    /// A screen profile has been read.
    fn display_read(&mut self, monitor: MonitorId, profile: IccProfile) {
        if self.display.on_result(monitor, profile) {
            let profile = self.display.profile().clone();
            eprintln!("Screen colour profile: {}", profile.description());
            self.viewer.set_display(profile);
        }
    }

    /// The toolbar. Returns what was pressed.
    fn toolbar(&mut self, ui: &mut egui::Ui, effects: &mut Vec<Effect>) -> Vec<Command> {
        let mut pressed = Vec::new();
        let view = self.session.view();
        let loading = view
            .loading
            .map(|(path, fraction)| (path.to_path_buf(), fraction));
        let photo_name = view.photo.as_ref().map(|p| {
            p.state
                .scan_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let saving = view.queue.busy;
        let editable = view.photo.as_ref().is_some_and(|p| !p.frozen);
        let can_undo = editable && view.photo.as_ref().is_some_and(|p| p.state.can_undo());
        let can_redo = editable && view.photo.as_ref().is_some_and(|p| p.state.can_redo());
        let badges: Vec<&'static str> = view
            .photo
            .as_ref()
            .map(|p| {
                let souped = p.state.doc().film.souped.then_some(SOUPED_TEXT);
                p.notice
                    .map(notice_text)
                    .into_iter()
                    .chain(souped)
                    .collect()
            })
            .unwrap_or_default();
        drop(view);
        let screen = self.display.profile().description().to_string();
        let mut cancel = false;
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Open…").clicked() {
                    pressed.push(Command::Open);
                }
                ui.separator();
                let has_photo = photo_name.is_some();
                if ui
                    .add_enabled(has_photo, egui::Button::new("Fit"))
                    .clicked()
                {
                    pressed.push(Command::Fit);
                }
                if ui
                    .add_enabled(has_photo, egui::Button::new("100%"))
                    .clicked()
                {
                    pressed.push(Command::ActualPixels);
                }
                if ui.add_enabled(has_photo, egui::Button::new("−")).clicked() {
                    pressed.push(Command::ZoomOut);
                }
                if ui.add_enabled(has_photo, egui::Button::new("+")).clicked() {
                    pressed.push(Command::ZoomIn);
                }
                ui.separator();
                let button = |ui: &mut egui::Ui, enabled: bool, text: &str, tip: &str| {
                    ui.add_enabled(enabled, egui::Button::new(text))
                        .on_hover_text(tip)
                        .clicked()
                };
                if button(
                    ui,
                    editable,
                    "Turn left",
                    "A quarter turn anticlockwise (Ctrl/Cmd+[)",
                ) {
                    pressed.push(Command::RotateCcw);
                }
                if button(
                    ui,
                    editable,
                    "Turn right",
                    "A quarter turn clockwise (Ctrl/Cmd+])",
                ) {
                    pressed.push(Command::RotateCw);
                }
                if button(ui, can_undo, "Undo", "Ctrl/Cmd+Z") {
                    pressed.push(Command::Undo);
                }
                if button(ui, can_redo, "Redo", "Ctrl/Cmd+Shift+Z") {
                    pressed.push(Command::Redo);
                }
                ui.separator();
                if let (Some(zoom), true) = (self.viewer.zoom(), has_photo) {
                    // Physical pixels per photo pixel: 100% is one to one.
                    ui.label(format!("{:.0}%", zoom * 100.0))
                        .on_hover_text(format!("Screen colour profile: {screen}"));
                }
                ui.separator();
                if let Some((path, fraction)) = &loading {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy())
                        .unwrap_or_default();
                    ui.label(format!("Opening {name}"));
                    ui.add(
                        egui::ProgressBar::new(*fraction)
                            .desired_width(160.0)
                            .show_percentage(),
                    );
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                } else if let Some(name) = &photo_name {
                    ui.label(name);
                }
                for text in &badges {
                    badge(ui, text);
                }
                if saving {
                    ui.separator();
                    ui.label(RichText::new("Saving…").weak());
                }
            });
        });
        if cancel {
            self.act(Action::CancelLoad, effects);
        }
        pressed
    }

    /// Every banner to show: its sentence and its answers. A banner with
    /// answers can't be closed; a refusal is news, and can.
    fn banner_list(&self) -> (Vec<(String, Vec<Answer>)>, bool) {
        let view = self.session.view();
        let dirty = view.photo.as_ref().is_some_and(|p| p.state.dirty());
        let frozen = view.photo.as_ref().is_some_and(|p| p.frozen);
        let mut list: Vec<(String, Vec<Answer>)> = view
            .banners
            .iter()
            .map(|banner| (banner.text(), answers(banner, dirty)))
            .collect();
        list.extend(
            view.refusal
                .map(|r| (refusal_text(r).to_string(), Vec::new())),
        );
        (list, frozen)
    }

    /// One banner's answers as buttons. Returns what was pressed.
    fn answer_buttons(ui: &mut egui::Ui, answers: &[Answer], enabled: bool) -> Option<Answer> {
        let mut pressed = None;
        for answer in answers {
            if ui
                .add_enabled(enabled, egui::Button::new(answer.label()).small())
                .clicked()
            {
                pressed = Some(*answer);
            }
        }
        pressed
    }

    /// Banners above the picture. News can be closed; a banner that needs
    /// a decision shows its answers instead, and stays until answered.
    fn banners(&mut self, ui: &mut egui::Ui, effects: &mut Vec<Effect>) {
        let (list, frozen) = self.banner_list();
        // A closed banner comes back if it goes away and returns.
        self.dismissed
            .retain(|d| list.iter().any(|(text, _)| text == d));
        let showing: Vec<(String, Vec<Answer>)> = list
            .into_iter()
            .filter(|(text, answers)| !answers.is_empty() || !self.dismissed.contains(text))
            .collect();
        if showing.is_empty() {
            return;
        }
        let mut pressed = None;
        egui::Panel::top("banners").show(ui, |ui| {
            // The theme's own warning colour, readable in light and dark.
            let colour = ui.visuals().warn_fg_color;
            for (text, answers) in showing {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&text).color(colour));
                    if answers.is_empty() {
                        if ui.small_button("Close").clicked() {
                            self.dismissed.push(text.clone());
                        }
                    } else if let Some(answer) = Self::answer_buttons(ui, &answers, !frozen) {
                        pressed = Some(answer);
                    }
                });
            }
        });
        if let Some(answer) = pressed {
            self.act(answer.action(), effects);
        }
    }

    /// The question asked when closing would lose something.
    fn close_dialog(&mut self, ctx: &egui::Context, effects: &mut Vec<Effect>) {
        let Some(step) = self.session.view().close else {
            return;
        };
        let text = match step {
            CloseStep::AskUnsaved => "Some edits haven't been saved. Close without saving them?",
            CloseStep::Wait => "Waiting for edits to finish saving…",
            CloseStep::AskExports => "An export is still running. Close and stop it?",
            CloseStep::CloseNow => return,
        };
        // What is holding the edits back, with the same answers as its
        // banner, so it can be settled here instead of thrown away.
        let (list, frozen) = self.banner_list();
        let reasons: Vec<(String, Vec<Answer>)> = if step == CloseStep::AskUnsaved {
            list.into_iter().filter(|(_, a)| !a.is_empty()).collect()
        } else {
            Vec::new()
        };
        let mut answer = None;
        egui::Window::new("Close PhotoEditor")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(text);
                for (reason, answers) in &reasons {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(reason).weak());
                        if let Some(a) = Self::answer_buttons(ui, answers, !frozen) {
                            answer = Some(a.action());
                        }
                    });
                }
                ui.horizontal(|ui| {
                    if ui.button("Close without saving").clicked() {
                        answer = Some(Action::CloseAnyway);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(Action::CancelClose);
                    }
                });
            });
        if let Some(action) = answer {
            self.act(action, effects);
        }
    }
}

/// A short note that stays in the top bar while it applies.
fn badge(ui: &mut egui::Ui, text: &str) {
    let colour = ui.visuals().warn_fg_color;
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, colour))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(colour));
        });
}

impl eframe::App for PhotoEditorApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let mut effects = Vec::new();
        self.check_display(&ctx, frame);

        // The window's close button goes through the session's gate.
        if ctx.input(|i| i.viewport().close_requested()) && !self.may_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.act(Action::RequestClose, &mut effects);
        }

        // A dropped scan is opened.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(path) = dropped.into_iter().find(|p| is_tiff(p)) {
            self.act(Action::Open(path), &mut effects);
        }

        let mut commands = ctx.input_mut(take_commands);
        commands.extend(self.toolbar(ui, &mut effects));
        if commands.contains(&Command::Open) {
            self.open_dialog(&mut effects);
        }
        // Before the photo is drawn, so a turn is shown (and re-fitted) at
        // once.
        for action in commands.iter().copied().filter_map(action_for) {
            self.act(action, &mut effects);
        }
        effects.extend(self.session.pump(Instant::now()));
        self.banners(ui, &mut effects);
        self.close_dialog(&ctx, &mut effects);

        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(BACKGROUND))
            .show(ui, |ui| {
                let view = self.session.view();
                match &view.photo {
                    Some(photo) => self
                        .viewer
                        .show(ui, photo, self.session.worker(), &commands),
                    None => {
                        self.viewer.clear();
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new("No photo open. Open a scan, or drop a TIFF here.")
                                    .weak(),
                            );
                        });
                    }
                }
            });

        // Something under way is looked at again soon.
        let view = self.session.view();
        let busy = view.loading.is_some()
            || view.queue.busy
            || view.photo.as_ref().is_some_and(|p| p.state.dirty());
        drop(view);
        if busy {
            ctx.request_repaint_after(POLL);
        }
        for effect in effects {
            match effect {
                Effect::Repaint => ctx.request_repaint(),
                Effect::CloseWindow => {
                    self.may_close = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                Effect::DisplayProfileRead { monitor, profile } => {
                    self.display_read(monitor, profile);
                    ctx.request_repaint();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tiffs_are_opened_when_dropped() {
        assert!(is_tiff(Path::new("/scans/Few.tif")));
        assert!(is_tiff(Path::new("/scans/FEW.TIFF")));
        assert!(!is_tiff(Path::new("/scans/notes.txt")));
        assert!(!is_tiff(Path::new("/scans/tif")));
    }

    #[test]
    fn every_refusal_has_a_sentence() {
        for refusal in [
            Refusal::Frozen,
            Refusal::NeedsDecision,
            Refusal::CarriedHeld,
            Refusal::NotNow,
            Refusal::TooLarge,
        ] {
            assert!(refusal_text(refusal).ends_with('.'));
        }
    }

    fn applied(command: Command) -> EditDoc {
        let mut doc = EditDoc::default();
        match action_for(command) {
            Some(Action::Edit(edit)) => edit(&mut doc),
            other => panic!("{command:?} gave {other:?}"),
        }
        doc
    }

    #[test]
    fn turns_are_edits_of_the_geometry() {
        let start = EditDoc::default().geometry;
        assert_eq!(applied(Command::RotateCw).geometry, start.rotate_cw());
        assert_eq!(applied(Command::RotateCcw).geometry, start.rotate_ccw());
    }

    #[test]
    fn undo_and_redo_go_to_the_session() {
        assert!(matches!(action_for(Command::Undo), Some(Action::Undo)));
        assert!(matches!(action_for(Command::Redo), Some(Action::Redo)));
        for view_only in [
            Command::Open,
            Command::Fit,
            Command::ActualPixels,
            Command::ZoomIn,
            Command::ZoomOut,
        ] {
            assert!(action_for(view_only).is_none(), "{view_only:?}");
        }
    }

    #[test]
    fn the_computer_reports_its_memory() {
        assert!(total_ram() >= 1024 * 1024 * 1024);
    }
}
