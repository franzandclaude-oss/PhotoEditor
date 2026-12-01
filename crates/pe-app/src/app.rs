//! The window: a thin shell over [`Session`]. It turns the toolbar, the
//! keyboard, dropped files and the window's close button into actions,
//! pumps the session every frame, and draws what the session's view says,
//! with the photo itself drawn by the [`Viewer`] (plan, Task 13b).

use crate::before_after::HeldKey;
use crate::debug::{Readout, edits_lines, screen_line, shows_conversion};
use crate::dirs::app_dirs;
use crate::disk_writer::DiskWriter;
use crate::display_profile::{
    DisplayProfileRead, DisplayProfileState, MonitorId, RECHECK, current_monitor, profile_source,
};
use crate::drag::DragDriver;
use crate::export::window::{ExportPhoto, ExportWindow, ExportWindowResult};
use crate::notices::{drawing_badges, photo_badges};
use crate::panels::balance::{
    BalanceChange, BalanceView, balance_change_actions, balance_header_edit, balance_panel,
};
use crate::panels::banners::{Answer, answers};
use crate::panels::bw_toning::{
    BwChange, BwView, ToningChange, ToningView, bw_change_actions, bw_header_edit, bw_panel,
    toning_change_actions, toning_header_edit, toning_offered, toning_panel,
};
use crate::panels::conversion::{
    ConversionChange, ConversionView, conversion_change_actions, conversion_header_edit,
    conversion_panel,
};
use crate::panels::curves::{
    CurveEdit, CurvesChange, CurvesPanel, CurvesView, curve_edit_actions, curves_ui,
};
use crate::panels::film_setup::{FilmSetupChange, FilmSetupView, TrimClick, film_setup_ui};
use crate::panels::histogram::{HistogramChange, HistogramView, histogram_ui};
use crate::panels::levels::{
    Eyedropper, LevelsChange, LevelsChannelPick, LevelsView, ToolKind, effective_pick, levels_ui,
};
use crate::panels::saturation::{
    SaturationChange, SaturationView, saturation_change_actions, saturation_header_edit,
    saturation_panel,
};
use crate::panels::settings_menu::{
    SettingsChange, SettingsMenu, SettingsView, curve_presets_row, settings_button,
    settings_windows,
};
use crate::panels::tool_panel::{PanelChange, ToolPanel, on_show, tool_panel};
use crate::panels::versions::{default_version_name, usable};
use crate::photo_state::{DiskStore, EditsStore};
use crate::save_queue::SaveQueue;
use crate::session::{Action, CloseStep, Effect, Refusal, Session};
use crate::shortcuts::{Command, PanelTarget, take_commands_while};
use crate::strip::listing::neighbour;
use crate::strip::ui::{RELIST_EVERY, Strip};
use crate::tools::{
    self, ClippingControl, ConversionDropper, CurveTools, NoteChange, SamplePurpose, ToolUse,
    conversion_dropper_in_use, escape_actions, eyedropper_in_use, image_tool,
    levels_change_actions, trim_in_use,
};
use crate::view::gpu_tiles::texture_budget;
use crate::view::viewer::{BACKGROUND, ViewOptions, Viewer};
use crate::worker::{Job, Worker};
use eframe::egui::{self, Align2, Key, Modifiers, RichText, ViewportCommand};
use pe_engine::{
    AutoMode, EditDoc, InputProfileChoice, Levels, ScanMemory, TileCache, cache_budget, scan_budget,
};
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
    /// A question about versions being asked.
    version_dialog: Option<VersionDialog>,
    /// The scans in the open photo's folder (Task 15).
    strip: Strip,
    /// The export window, while it is open (Task 16).
    export_window: Option<ExportWindow>,
    /// What the export window asks for after the worker's answer about
    /// its destination, acted on at the next frame (S2-F1).
    export_window_reply: Option<ExportWindowResult>,
    /// Last frame: whether the window was in front, and whether the save
    /// queue was busy.
    was_focused: bool,
    was_saving: bool,
    /// The `--debug` readout, when asked for.
    debug: Option<Readout>,
    /// The Levels panel: open at the start (design 11.1).
    levels_panel: ToolPanel,
    /// The Colour balance, Saturation, Black-and-white and Toning panels:
    /// closed at the start.
    balance_panel: ToolPanel,
    saturation_panel: ToolPanel,
    /// The Negative Conversion panel (stage 3, Task 10): open at the start,
    /// drawn for a raw negative only.
    conversion_panel: ToolPanel,
    bw_panel: ToolPanel,
    toning_panel: ToolPanel,
    /// The Levels channel picked.
    levels_pick: LevelsChannelPick,
    /// The Curves panel and its editor (Task 13).
    curves: CurvesPanel,
    /// The drag the panels are making (Task 11).
    drag: DragDriver,
    /// Whether the clipping overlay is on (Task 12).
    clip: ClippingControl,
    /// What the last eyedropper click had to say, shown under the buttons
    /// while the eyedropper is in use.
    eyedropper_note: Option<&'static str>,
    /// Whether `\` is held (Task 17), kept from the key events.
    held_key: HeldKey,
    /// Whether a text field had the keyboard at the end of the last frame:
    /// egui clears the focus on Esc before `ui` runs, so Esc reads this
    /// (decision 99).
    text_had_keyboard: bool,
    /// The Curves tools on the image: the on-image button, the press under
    /// way and the marker (Task 14).
    curve_tools: CurveTools,
    /// The Settings menu's windows and the Curves *Presets* row (Task 18).
    settings: SettingsMenu,
    /// A tool panel a shortcut asked for (Task 19): the panel column
    /// scrolls to its title in the next frame it is drawn.
    reveal: Option<PanelTarget>,
    /// The trim being made while the trim tool is in use: its use and the
    /// trim as held (unturned, level 0 pixels); saved only by Enter or
    /// *Done* (Task 12).
    trim_held: Option<(ToolUse, pe_engine::Trim)>,
    /// Whether the Film Setup panel was unfolded when last drawn: the trim
    /// tool of a raw positive lives there (Task 12).
    film_setup_open: bool,
}

#[cfg(test)]
#[path = "app/conversion_panel.rs"]
mod conversion_panel;
#[cfg(test)]
#[path = "app/curve_image.rs"]
mod curve_image;
#[cfg(test)]
#[path = "app/curve_keys.rs"]
mod curve_keys;
#[cfg(test)]
#[path = "app/panel_shortcuts.rs"]
mod panel_shortcuts;
#[cfg(test)]
#[path = "app/review_input_order.rs"]
mod review_input_order;
#[cfg(test)]
#[path = "app/steady_layout.rs"]
mod steady_layout;
#[cfg(test)]
#[path = "app/trim_window.rs"]
mod trim_window;

mod top_bar;
#[cfg(test)]
#[path = "app/top_bar_layout.rs"]
mod top_bar_layout;
#[cfg(test)]
#[path = "app/version_enter.rs"]
mod version_enter;

/// A question about versions, with what has been typed so far.
enum VersionDialog {
    New(String),
    Rename(usize, String),
    Delete(usize),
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
        Refusal::Working => "Working out the conversion. Wait a moment, then try again.",
        Refusal::Dropper(why) | Refusal::Preset(why) => why,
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
        Command::Export
        | Command::Open
        | Command::Fit
        | Command::ActualPixels
        | Command::ZoomIn
        | Command::ZoomOut
        | Command::ToggleSplit
        | Command::ShowPanel(_) => None,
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
            settings: SettingsMenu::default(),
            held_key: HeldKey::default(),
            text_had_keyboard: false,
            reveal: None,
            film_setup_open: false,
            trim_held: None,
            conversion_panel: ToolPanel {
                title: crate::panels::conversion::TITLE,
                open: true,
            },
        }
    }

    /// Shows the `--debug` readout: frame rate, open-to-sharp time and the
    /// worker's tile counts.
    pub fn show_debug(&mut self) {
        self.debug = Some(Readout::default());
    }

    /// Opens `path`, as if it had been chosen in the Open dialog.
    pub fn open(&mut self, path: PathBuf) {
        let mut effects = Vec::new();
        self.act(Action::Open(path), &mut effects);
    }

    fn act(&mut self, action: Action, effects: &mut Vec<Effect>) {
        let now = Instant::now();
        if let (Some(debug), Action::Open(path)) = (&mut self.debug, &action) {
            let shown = self.session.view().photo.as_ref().map(|p| p.generation);
            debug.timer.opened(path.clone(), now, shown);
        }
        effects.extend(self.session.act(action, now));
    }

    /// The `--debug` readout, in the top right corner over the photo.
    fn debug_readout(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(debug) = &mut self.debug else {
            return;
        };
        let now = Instant::now();
        debug.rate.tick(now);
        {
            let view = self.session.view();
            let shown = view
                .photo
                .as_ref()
                .map(|p| (p.state.scan_path.as_path(), p.generation));
            let converted = view
                .photo
                .as_ref()
                .is_some_and(|p| shows_conversion(p.state.doc(), p.working.is_some()));
            debug
                .timer
                .frame(now, shown, self.viewer.sharp(), converted);
        }
        let stats = self.session.worker().stats();
        let mb = |bytes: u64| bytes as f64 / 1e6;
        let mut lines = vec![
            format!(
                "{} frames in the last second; longest gap {} ms",
                debug.rate.per_second(now),
                debug.rate.longest_gap(now).as_millis()
            ),
            match frame.info().cpu_usage {
                Some(seconds) => format!("drawing this window: {:.1} ms a frame", seconds * 1e3),
                None => "drawing this window: not known yet".to_string(),
            },
        ];
        lines.push(if debug.timer.waiting() {
            "open to sharp: waiting…".to_string()
        } else {
            match debug.timer.last() {
                Some((path, took)) => format!(
                    "open to sharp: {:.2} s ({})",
                    took.as_secs_f64(),
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                None => "open to sharp: nothing opened yet".to_string(),
            }
        });
        lines.push(format!(
            "tiles drawn {}, failed {}, skipped {}",
            stats.tiles_rendered, stats.tiles_failed, stats.tiles_skipped
        ));
        lines.extend(edits_lines(self.viewer.edits_drawn(now)));
        lines.push(screen_line(self.session.worker().screen_path().as_ref()));
        lines.push(format!(
            "photo buffers {:.0} MB",
            mb(self.session.memory().used())
        ));
        egui::Area::new(egui::Id::unique("debug-readout"))
            .anchor(Align2::RIGHT_TOP, [-8.0, 48.0])
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    for line in &lines {
                        ui.label(RichText::new(line).monospace().small());
                    }
                });
            });
        // Kept up to date while nothing else is drawing.
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    /// The strip of the folder's scans along the bottom, and the arrow keys
    /// that step through them. Opening one goes through the session, which
    /// hands the current photo's edits to the save queue first and cancels
    /// a load under way (Task 14).
    fn thumbnail_strip(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        effects: &mut Vec<Effect>,
    ) {
        let (open, saving) = {
            let view = self.session.view();
            let open = view
                .loading
                .map(|(path, _)| path.to_path_buf())
                .or_else(|| view.photo.as_ref().map(|p| p.state.scan_path.clone()));
            (open, view.queue.busy)
        };
        let focused = ctx.input(|i| i.focused);
        // Back in front: files may have come or gone.
        let relist = focused && !self.was_focused;
        self.was_focused = focused;
        self.strip.follow(
            open.as_deref().and_then(Path::parent),
            relist,
            focused,
            Instant::now(),
            self.session.worker(),
        );
        if focused {
            // A scan copied in sends the window no event, so the folder is
            // listed again now and then.
            ctx.request_repaint_after(RELIST_EVERY);
        }
        // Saves have landed: the edited look may have changed.
        if self.was_saving && !saving {
            self.strip.refresh();
        }
        self.was_saving = saving;

        let mut go = self.strip.show(ui, open.as_deref(), self.session.worker());
        // Left and right step through the folder, unless something (a
        // list, a text box) has the keyboard.
        let free = ctx.memory(|m| m.focused().is_none())
            && self.version_dialog.is_none()
            && self.export_window.is_none()
            && !self.settings.any_open()
            // The trim tool keeps the arrow keys (Task 12).
            && !self
                .session
                .view()
                .photo
                .is_some_and(|photo| trim_in_use(&photo.tool_uses).is_some());
        if free && let Some(current) = &open {
            let step = ctx.input_mut(|i| {
                let right = i.count_and_consume_key(Modifiers::NONE, Key::ArrowRight) as i32;
                let left = i.count_and_consume_key(Modifiers::NONE, Key::ArrowLeft) as i32;
                right - left
            });
            if step != 0 {
                go = go.or_else(|| neighbour(self.strip.scans(), current, step.signum()));
            }
        }
        if let Some(path) = go {
            self.act(Action::Open(path), effects);
        }
    }

    /// Opens the export window for the open photo, if it may be exported.
    fn open_export_window(&mut self) {
        if self.export_window.is_some() || self.session.may_export().is_err() {
            return;
        }
        let presets = self.session.dirs().documents.join("Export Presets");
        let view = self.session.view();
        if let Some(photo) = &view.photo {
            self.export_window = Some(ExportWindow::new(photo, presets));
            // An answer meant for an earlier window is not this one's.
            self.export_window_reply = None;
        }
    }

    /// The export window, while open.
    fn export_window(&mut self, ctx: &egui::Context, effects: &mut Vec<Effect>) {
        let Some(window) = &mut self.export_window else {
            return;
        };
        window.preset_answers(self.session.worker().take_export_preset_answers());
        let shown = {
            let view = self.session.view();
            // The window belongs to the opening of the photo it was opened
            // for.
            let Some(photo) = view.photo.as_ref().filter(|p| window.is_for(p)) else {
                self.export_window = None;
                return;
            };
            window.show(ctx, ExportPhoto::of(photo))
        };
        match window_choice(shown, &mut self.export_window_reply) {
            None => {}
            Some(ExportWindowResult::Close) => self.export_window = None,
            Some(
                asked @ (ExportWindowResult::ListPresets { .. }
                | ExportWindowResult::SavePreset { .. }),
            ) => {
                if let Some(job) = asked.into_job() {
                    self.session.worker().submit(job);
                }
            }
            Some(ExportWindowResult::CheckDestination { folder, dest }) => {
                self.act(Action::CheckDestination { folder, dest }, effects);
            }
            Some(ExportWindowResult::Export(request)) => {
                self.export_window = None;
                self.act(Action::Export(request), effects);
            }
        }
    }

    /// In the top bar: an export's progress with Cancel, how many wait,
    /// and the last result with *Show in folder*.
    fn export_status(&mut self, ui: &mut egui::Ui, effects: &mut Vec<Effect>) {
        let status = self.session.view().exports.clone();
        let warn = ui.visuals().warn_fg_color;
        if let Some(fraction) = status.running {
            // One small item: the bar with Cancel; the queue is on hover.
            let queued = match status.queued {
                0 => String::new(),
                n => format!(", {n} queued"),
            };
            ui.add(
                egui::ProgressBar::new(fraction)
                    .desired_width(90.0)
                    .show_percentage(),
            )
            .on_hover_text(format!("Exporting{queued}"));
            if ui.button("Cancel").clicked() {
                self.act(Action::CancelExports, effects);
            }
        }
        // A question that needs its answer stays in the bar, short, with
        // the whole text on hover: an export whose destination changed
        // while it waited (S2-F1, B6).
        if let Some(asking) = &status.confirm_again {
            ui.label(RichText::new("Replace it?").color(warn))
                .on_hover_text(format!("{}\n{}", asking.text, asking.dest.display()));
            if ui.small_button("Replace").clicked() {
                self.act(Action::ReplaceAgain, effects);
            }
            if ui.small_button("Cancel").clicked() {
                self.act(Action::CancelReplaceAgain, effects);
            }
        }
        // The rest is information: one small item, the text and the
        // buttons in a pop-up.
        // Exports asked about again and dropped without being made.
        if let Some(text) = &status.not_exported {
            let buttons: &[&str] = match status.last.is_none() {
                true => &["Close"],
                false => &[],
            };
            if top_bar::info_item(ui, "Not exported", Some(warn), text, buttons) == Some(0) {
                self.act(Action::DismissExportResult, effects);
            }
        }
        match &status.last {
            Some(Ok(path)) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let text = format!("Exported to {name}\n{}", path.display());
                match top_bar::info_item(ui, "Exported", None, &text, &["Show in folder", "Close"])
                {
                    Some(0) => show_in_folder(path),
                    Some(_) => self.act(Action::DismissExportResult, effects),
                    None => {}
                }
            }
            Some(Err(why)) => {
                let closed =
                    top_bar::info_item(ui, "Export failed", Some(warn), why, &["Close"]).is_some();
                if closed {
                    self.act(Action::DismissExportResult, effects);
                }
            }
            None => {}
        }
    }

    /// A panel shortcut. A folded panel is unfolded and the column scrolls
    /// to it; an open one wholly on show is folded, as a click on the
    /// title does (nothing else changes, and nothing is undoable); an open
    /// one cut off or out of sight is scrolled to, not folded, since
    /// folding what the user can't see would be a surprise. A panel this
    /// photo isn't offered (colour tools on a grey scan) is left alone.
    fn show_panel(&mut self, ctx: &egui::Context, target: PanelTarget) {
        let (gray, raw_negative) = self
            .session
            .view()
            .photo
            .as_ref()
            .map(|p| (p.scan.level0.channels == 1, p.state.doc().is_raw_negative()))
            .unzip();
        // The Negative Conversion panel is for a raw negative, colour or
        // grey, and nothing else (B15).
        let offered = match (gray, target) {
            (None, _) => false,
            (Some(_), PanelTarget::Conversion) => raw_negative == Some(true),
            (Some(_), PanelTarget::Levels | PanelTarget::Curves) => true,
            (Some(gray), _) => !gray,
        };
        if !offered {
            return;
        }
        let panel = match target {
            PanelTarget::Levels => &mut self.levels_panel,
            PanelTarget::Curves => &mut self.curves.panel,
            PanelTarget::ColourBalance => &mut self.balance_panel,
            PanelTarget::Saturation => &mut self.saturation_panel,
            PanelTarget::BlackAndWhite => &mut self.bw_panel,
            PanelTarget::Conversion => &mut self.conversion_panel,
        };
        if panel.open && on_show(ctx, panel.title) {
            panel.open = false;
        } else {
            panel.open = true;
            self.reveal = Some(target);
        }
    }

    /// The tool panels down the right side, while a photo is open (design
    /// 11.1): the histogram; Levels, open; then, closed, Film setup, Colour
    /// balance, Curves, Saturation & Vibrance, Black & White, Toning.
    /// Colour balance, Saturation and Black-and-white are not drawn for a
    /// grey scan; Toning is greyed unless the scan is grey or
    /// black-and-white is on. Versions stay in the top bar.
    fn tool_panels(
        &mut self,
        ui: &mut egui::Ui,
        keep_plot_keyboard: bool,
        effects: &mut Vec<Effect>,
    ) {
        // Asked for once: whatever happens this frame, it is spent.
        let reveal = self.reveal.take();
        // A frame with no mouse button down ends any open drag, and one
        // the session closed (an undo) is left alone until the button is up.
        let (button_down, pressed) = ui
            .ctx()
            .input(|i| (i.pointer.any_down(), i.pointer.any_pressed()));
        let open_drag = self.session.view().photo.as_ref().and_then(|p| p.drag);
        if let Some(end) = self.drag.frame(button_down, pressed, open_drag) {
            self.act(end, effects);
        }
        // An Alt-drag shows the clipping overlay in the frames its steps
        // say so (below), so it is off the moment the drag is not.
        self.clip.begin_frame();

        let mut levels_change = None;
        let mut curves_change = None;
        let mut curves_header = None;
        let mut panel_change = None;
        let mut film_change = None;
        let mut film_open = false;
        let mut conversion_header: Option<PanelChange> = None;
        let mut conversion_change = None;
        let mut balance_header: Option<PanelChange> = None;
        let mut balance_change: Option<BalanceChange> = None;
        let mut saturation_header: Option<PanelChange> = None;
        let mut saturation_change: Option<SaturationChange> = None;
        let mut bw_header: Option<PanelChange> = None;
        let mut bw_change: Option<BwChange> = None;
        let mut toning_header: Option<PanelChange> = None;
        let mut toning_change: Option<ToningChange> = None;
        let mut histogram_change = None;
        let mut settings_changes: Vec<SettingsChange> = Vec::new();
        let eyedropper_use: Option<(ToolUse, ToolKind, Eyedropper)>;
        let conversion_use: Option<(ToolUse, ConversionDropper)>;
        {
            let session = self.session.view();
            let Some(photo) = &session.photo else {
                // A window belongs to a photo: none open, none shown.
                self.settings.close();
                return;
            };
            let doc = photo.state.doc();
            let gray = photo.scan.level0.channels == 1;
            let editable = !photo.frozen;
            let pick = effective_pick(self.levels_pick, gray);
            let auto = (doc.input_profile == InputProfileChoice::Auto)
                .then(|| photo.renderer.effective_input_profile(doc).ok())
                .flatten()
                .map(|(profile, _)| profile.description().to_string());
            let film = FilmSetupView {
                film: doc.film.clone(),
                profile: doc.input_profile.clone(),
                auto,
                gray,
                editable,
                trim_offered: doc.film.scan_type == pe_engine::ScanType::RawPositive
                    && crate::trim_tool::offered((
                        photo.scan.level0.width,
                        photo.scan.level0.height,
                    )),
                trimming: trim_in_use(&photo.tool_uses).is_some(),
            };
            let shown = photo.shown_histogram();
            let histogram = shown.map(|now| now.histogram);
            let histogram_current = shown.is_none_or(|now| now.current);
            // The Levels graph is of the picture going into Levels, so it
            // lines up under the handles (Ste, 17 November).
            let levels_shown = photo.shown_levels_histogram();
            let levels_graph = levels_shown.map(|now| now.histogram);
            let levels_graph_current = levels_shown.is_none_or(|now| now.current);
            eyedropper_use = eyedropper_in_use(&photo.tool_uses);
            conversion_use = conversion_dropper_in_use(&photo.tool_uses);
            // *On image* goes down, as the eyedroppers do, with Curves
            // switched off (an Undo, say) or another photo or version.
            self.curve_tools.keep_armed(
                (photo.state.photo, photo.state.current_version()),
                doc.tone.curves.on,
            );
            // Each panel draws its own eyedropper pressed in.
            let eyedropper_of = |kind: ToolKind| {
                eyedropper_use
                    .filter(|&(_, panel, _)| panel == kind)
                    .map(|(_, _, which)| which)
            };
            let eyedropper = eyedropper_of(ToolKind::Levels);
            let clipping = self.clip.toggle();
            // What the eyedropper last said, while it is in use.
            let note = eyedropper.and(self.eyedropper_note);
            let curves_shown = photo.shown_curves_histogram();
            let curves_graph = curves_shown.map(|now| now.histogram);
            let curves_graph_current = curves_shown.is_none_or(|now| now.current);
            // An Undo, a photo or version switch, or a reset changes the
            // curve from outside: the selection goes (B12).
            self.curves.observe(
                photo.state.photo,
                photo.state.current_version(),
                &doc.tone.curves,
            );
            let levels_panel = &mut self.levels_panel;
            let curves = &mut self.curves;
            let conversion_open = &mut self.conversion_panel;
            let balance_open = &mut self.balance_panel;
            let saturation_open = &mut self.saturation_panel;
            let bw_open = &mut self.bw_panel;
            let toning_open = &mut self.toning_panel;
            let curve_tools = &self.curve_tools;
            let settings = &mut self.settings;
            let settings_view = SettingsView {
                presets: &session.presets,
                scan_type: doc.film.scan_type,
                channels: photo.scan.level0.channels,
                editable,
                scan: Some(photo.state.scan_path.as_path()),
            };
            egui::Panel::right("tool_panels")
                .resizable(false)
                .default_size(260.0)
                .show(ui, |ui| {
                    // A permanent bar beside the panels, not egui's floating one:
                    // that one widened over the content when the mouse came near
                    // the edge and covered the curve's white end point (PC,
                    // 24 November).
                    ui.spacing_mut().scroll = panel_scroll_style();
                    egui::ScrollArea::vertical()
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show(ui, |ui| {
                            ui.add_space(6.0);
                            settings_changes.extend(settings_button(ui, settings, &settings_view));
                            ui.add_space(6.0);
                            histogram_change = histogram_ui(
                                ui,
                                &HistogramView {
                                    histogram,
                                    current: histogram_current,
                                    gray,
                                    clipping,
                                },
                            );
                            ui.add_space(6.0);
                            reveal_at(ui, reveal, PanelTarget::Levels);
                            ui.add_enabled_ui(editable, |ui| {
                                let levels = LevelsView {
                                    levels: &doc.tone.levels,
                                    pick,
                                    histogram: levels_graph,
                                    histogram_current: levels_graph_current,
                                    gray,
                                    eyedropper,
                                    note,
                                };
                                let (changed, body) =
                                    tool_panel(ui, levels_panel, doc.tone.levels.on, |ui| {
                                        levels_ui(ui, &levels)
                                    });
                                panel_change = changed;
                                levels_change = body.flatten();
                            });
                            ui.separator();
                            film_open = egui::CollapsingHeader::new(
                                egui::RichText::new("Film Setup").strong(),
                            )
                            .default_open(false)
                            .show(ui, |ui| film_change = film_setup_ui(ui, &film))
                            .body_returned
                            .is_some();
                            ui.add_space(6.0);
                            // After Film Setup, for every raw negative and
                            // nothing else (design 11.1, B15). While Auto
                            // has not answered there is no conversion yet:
                            // the panel shows the plain one, greyed.
                            if doc.is_raw_negative() {
                                reveal_at(ui, reveal, PanelTarget::Conversion);
                                let plain;
                                let conversion = match &doc.conversion {
                                    Some(c) => c,
                                    None => {
                                        plain = pe_engine::Conversion::default();
                                        &plain
                                    }
                                };
                                ui.add_enabled_ui(editable, |ui| {
                                    let view = ConversionView {
                                        conversion,
                                        gray,
                                        working: photo.working.is_some(),
                                        unconverted: photo.working.is_none()
                                            && doc.conversion.is_none(),
                                        dropper: conversion_use.map(|(_, which)| which),
                                        // Not while the conversion is switched off: that
                                        // puts the tool down.
                                        trim_offered: conversion.on
                                            && crate::trim_tool::offered((
                                                photo.scan.level0.width,
                                                photo.scan.level0.height,
                                            )),
                                        trimming: trim_in_use(&photo.tool_uses).is_some(),
                                    };
                                    (conversion_header, conversion_change) =
                                        conversion_panel(ui, conversion_open, &view);
                                });
                                ui.add_space(6.0);
                            }
                            reveal_at(ui, reveal, PanelTarget::ColourBalance);
                            ui.add_enabled_ui(editable, |ui| {
                                let view = BalanceView {
                                    balance: &doc.tone.balance,
                                };
                                (balance_header, balance_change) =
                                    balance_panel(ui, balance_open, &view, gray);
                            });
                            if !gray {
                                ui.add_space(6.0);
                            }
                            reveal_at(ui, reveal, PanelTarget::Curves);
                            ui.add_enabled_ui(editable, |ui| {
                                let view = CurvesView {
                                    curves: &doc.tone.curves,
                                    histogram: curves_graph,
                                    histogram_current: curves_graph_current,
                                    gray,
                                    eyedropper: eyedropper_of(ToolKind::Curves),
                                    on_image: curve_tools.on_image,
                                    marker: curve_tools.marker_input(curves.editor.channel),
                                    keep_keyboard: keep_plot_keyboard,
                                };
                                let mut header = curves.panel;
                                let (changed, body) =
                                    tool_panel(ui, &mut header, doc.tone.curves.on, |ui| {
                                        let preset =
                                            curve_presets_row(ui, settings, &settings_view);
                                        (curves_ui(ui, curves, &view), preset)
                                    });
                                curves.panel = header;
                                curves_header = changed;
                                if let Some((edit, preset)) = body {
                                    curves_change = edit;
                                    settings_changes.extend(preset);
                                }
                            });
                            if !gray {
                                ui.add_space(6.0);
                            }
                            reveal_at(ui, reveal, PanelTarget::Saturation);
                            ui.add_enabled_ui(editable, |ui| {
                                let view = SaturationView {
                                    saturation: &doc.tone.saturation,
                                };
                                (saturation_header, saturation_change) =
                                    saturation_panel(ui, saturation_open, &view, gray);
                            });
                            if !gray {
                                ui.add_space(6.0);
                            }
                            reveal_at(ui, reveal, PanelTarget::BlackAndWhite);
                            ui.add_enabled_ui(editable, |ui| {
                                let view = BwView { bw: &doc.tone.bw };
                                (bw_header, bw_change) = bw_panel(ui, bw_open, &view, gray);
                            });
                            if !gray {
                                ui.add_space(6.0);
                            }
                            ui.add_enabled_ui(editable, |ui| {
                                let view = ToningView {
                                    toning: &doc.tone.toning,
                                };
                                let offered = toning_offered(gray, doc.tone.bw.on);
                                (toning_header, toning_change) =
                                    toning_panel(ui, toning_open, &view, offered);
                            });
                        });
                });
            settings_changes.extend(settings_windows(ui.ctx(), settings, &settings_view));
        }
        for change in settings_changes {
            let action = match change {
                SettingsChange::List => Action::ListPresets,
                SettingsChange::Apply(groups) => Action::ApplySettings(groups),
                SettingsChange::ApplyCurves(groups) => Action::ApplyCurvePreset(groups),
                SettingsChange::Save { name, groups } => Action::SavePreset { name, groups },
                SettingsChange::Copy(groups) => Action::CopyFromPrevious(groups),
            };
            self.act(action, effects);
        }

        if let Some(HistogramChange::ShowClipping(on)) = histogram_change {
            self.clip.set_toggle(on);
        }
        self.film_setup_open = film_open;
        if let Some(change) = panel_change {
            // A tool that is switched off has no eyedropper in use.
            if change == PanelChange::On(false) {
                self.levels_switched_off(eyedropper_use, effects);
            }
            let edit: Box<dyn FnOnce(&mut EditDoc)> = match change {
                PanelChange::On(on) => Box::new(move |doc| doc.tone.levels.on = on),
                PanelChange::Reset => Box::new(|doc| {
                    let on = doc.tone.levels.on;
                    doc.tone.levels = Levels {
                        on,
                        ..Levels::default()
                    };
                }),
            };
            self.act(Action::Edit(edit), effects);
        }
        if let Some(change) = conversion_header {
            self.conversion_header(change, effects);
        }
        if let Some(ConversionChange::Eyedropper(which)) = conversion_change {
            self.conversion_dropper_button(which, conversion_use, effects);
        } else if let Some(ConversionChange::Trim(click)) = conversion_change {
            self.trim_button(click, effects);
        } else if let Some(change) = conversion_change {
            let actions =
                conversion_change_actions(change, &mut self.drag, || self.session.drag_token());
            for action in actions {
                self.act(action, effects);
            }
        }
        if let Some(change) = balance_header {
            self.act(Action::Edit(balance_header_edit(change)), effects);
        }
        if let Some(change) = balance_change {
            let actions =
                balance_change_actions(change, &mut self.drag, || self.session.drag_token());
            for action in actions {
                self.act(action, effects);
            }
        }
        if let Some(change) = saturation_header {
            self.act(Action::Edit(saturation_header_edit(change)), effects);
        }
        if let Some(change) = saturation_change {
            let actions =
                saturation_change_actions(change, &mut self.drag, || self.session.drag_token());
            for action in actions {
                self.act(action, effects);
            }
        }
        if let Some(change) = bw_header {
            self.act(Action::Edit(bw_header_edit(change)), effects);
        }
        if let Some(change) = bw_change {
            let actions = bw_change_actions(change, &mut self.drag, || self.session.drag_token());
            for action in actions {
                self.act(action, effects);
            }
        }
        if let Some(change) = toning_header {
            self.act(Action::Edit(toning_header_edit(change)), effects);
        }
        if let Some(change) = toning_change {
            let actions =
                toning_change_actions(change, &mut self.drag, || self.session.drag_token());
            for action in actions {
                self.act(action, effects);
            }
        }
        self.curves_actions(curves_header, curves_change, eyedropper_use, effects);
        match levels_change {
            None => {}
            Some(LevelsChange::Pick(pick)) => self.levels_pick = pick,
            Some(change @ LevelsChange::Set { .. }) => {
                let actions = levels_change_actions(change, &mut self.drag, &mut self.clip, || {
                    self.session.drag_token()
                });
                for action in actions {
                    self.act(action, effects);
                }
            }
            // The button of the eyedropper in use puts it down; another
            // takes it up in its place (the session ends the old use).
            Some(LevelsChange::Eyedropper(which)) => {
                self.eyedropper_button(ToolKind::Levels, which, eyedropper_use, effects)
            }
        }
        let action = match film_change {
            None => return,
            Some(FilmSetupChange::ProfileFromFile) => {
                let picked = rfd::FileDialog::new()
                    .set_title("Choose the scan's colour profile")
                    .add_filter("Colour profiles", &["icc", "icm"])
                    .pick_file();
                match picked {
                    Some(path) => Action::ChooseProfileFile(path),
                    None => return,
                }
            }
            Some(FilmSetupChange::ScanType(t)) => {
                Action::Edit(Box::new(move |doc: &mut EditDoc| doc.film.scan_type = t))
            }
            Some(FilmSetupChange::Trim(click)) => {
                self.trim_button(click, effects);
                return;
            }
            Some(FilmSetupChange::Film(f)) => {
                Action::Edit(Box::new(move |doc: &mut EditDoc| doc.film.film = f))
            }
            Some(FilmSetupChange::Tick(tick, on)) => {
                Action::Edit(Box::new(move |doc: &mut EditDoc| {
                    tick.set(&mut doc.film, on)
                }))
            }
            Some(FilmSetupChange::Profile(choice)) => {
                Action::Edit(Box::new(move |doc: &mut EditDoc| {
                    doc.input_profile = choice
                }))
            }
        };
        self.act(action, effects);
    }

    /// What the Negative Conversion panel's header asked for: the switch
    /// (off shows the negative with the tone tools still applied, call
    /// C11) or Reset (the neutral conversion on the same base).
    fn conversion_header(&mut self, change: PanelChange, effects: &mut Vec<Effect>) {
        // A tool that is switched off has no eyedropper in use.
        if change == PanelChange::On(false) {
            let in_use = self
                .session
                .view()
                .photo
                .and_then(|photo| conversion_dropper_in_use(&photo.tool_uses));
            if let Some((used, _)) = in_use {
                self.act(Action::EndToolUse(used), effects);
            }
        }
        self.act(Action::Edit(conversion_header_edit(change)), effects);
    }

    /// What the Curves panel's header and body asked for, acted on (Task 13).
    fn curves_actions(
        &mut self,
        header: Option<PanelChange>,
        change: Option<CurvesChange>,
        eyedropper_use: Option<(ToolUse, ToolKind, Eyedropper)>,
        effects: &mut Vec<Effect>,
    ) {
        match header {
            None => {}
            Some(PanelChange::On(on)) => {
                // A tool that is switched off has no image tool in use.
                if !on {
                    self.curve_tools.on_image = false;
                    if let Some((used, ToolKind::Curves, _)) = eyedropper_use {
                        self.act(Action::EndToolUse(used), effects);
                    }
                }
                self.act(
                    Action::Edit(Box::new(move |doc| doc.tone.curves.on = on)),
                    effects,
                );
            }
            Some(PanelChange::Reset) => {
                let actions = curve_edit_actions(CurveEdit::ResetAll, &mut self.drag, || None);
                for action in actions {
                    self.act(action, effects);
                }
            }
        }
        match change {
            None => {}
            Some(CurvesChange::Pick(channel)) => self.curves.editor.set_channel(channel),
            // The button of the eyedropper in use puts it down; another
            // takes it up in its place. The eyedroppers and *On image* are
            // one choice: taking one up puts the other down.
            Some(CurvesChange::Eyedropper(which)) => {
                self.eyedropper_button(ToolKind::Curves, which, eyedropper_use, effects)
            }
            Some(CurvesChange::OnImage) => {
                self.curve_tools.on_image = !self.curve_tools.on_image;
                if self.curve_tools.on_image
                    && let Some((used, _, _)) = eyedropper_use
                {
                    self.act(Action::EndToolUse(used), effects);
                }
                let conversion = self
                    .session
                    .view()
                    .photo
                    .and_then(|photo| conversion_dropper_in_use(&photo.tool_uses));
                if self.curve_tools.on_image
                    && let Some((used, _)) = conversion
                {
                    self.act(Action::EndToolUse(used), effects);
                }
                let trim = self
                    .session
                    .view()
                    .photo
                    .and_then(|photo| trim_in_use(&photo.tool_uses));
                if self.curve_tools.on_image
                    && let Some(used) = trim
                {
                    self.act(Action::EndToolUse(used), effects);
                }
            }
            Some(CurvesChange::Edit(edit)) => {
                self.curves.made(&edit);
                let actions =
                    curve_edit_actions(edit, &mut self.drag, || self.session.drag_token());
                for action in actions {
                    self.act(action, effects);
                }
            }
        }
    }

    /// Ends a press on the photo that is over, before this frame's replies.
    /// Returns whether one ended.
    fn end_curve_press(&mut self, ctx: &egui::Context, effects: &mut Vec<Effect>) -> bool {
        if !self.curve_tools.pressed() {
            return false;
        }
        let down = ctx.input(|i| i.pointer.primary_down());
        let channel = self.curves.editor.channel;
        self.curve_tools.frame(
            &mut self.session,
            &mut self.drag,
            down,
            None,
            channel,
            Instant::now(),
            effects,
        );
        !self.curve_tools.pressed()
    }

    /// Whether the curve plot has the keyboard.
    fn plot_has_keyboard(&self, ctx: &egui::Context) -> bool {
        self.curves
            .plot_id
            .is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
    }

    /// The Curves tools on the image, once the photo has been drawn (Task
    /// 14): a press on it with the on-image button, the point that press
    /// took following the pointer up and down, and the marker.
    fn curve_tools_frame(
        &mut self,
        ctx: &egui::Context,
        photo_open: bool,
        press: Option<crate::view::viewer::ImageClick>,
        hover: Option<crate::view::viewer::ImageClick>,
        span: f32,
        effects: &mut Vec<Effect>,
    ) {
        if !photo_open {
            self.curve_tools.reset();
            return;
        }
        let now = Instant::now();
        let channel = self.curves.editor.channel;
        let (down, pointer_y) = ctx.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.latest_pos().map(|at| at.y),
            )
        });
        // The press under way first: its channel, its button and its drag.
        let made = self.curve_tools.frame(
            &mut self.session,
            &mut self.drag,
            down,
            pointer_y,
            channel,
            now,
            effects,
        );
        for edit in &made {
            self.curves.made(edit);
        }
        if let (Some(click), Some(y)) = (press, pointer_y) {
            self.curve_tools.press(
                &mut self.session,
                &mut self.drag,
                channel,
                click,
                y,
                span,
                now,
                effects,
            );
        }
        // The marker: while the pointer is over the photo and the Curves
        // panel is open. It asks for no new sample while a button is down.
        let want = match self.curves.panel.open {
            true => hover.map(|click| (channel, click)),
            false => None,
        };
        self.curve_tools
            .marker(&mut self.session, want, !down, now, effects);
        if !made.is_empty() || self.curve_tools.pressed() {
            ctx.request_repaint();
        }
    }

    /// Levels is switched off: the Levels eyedropper, if it is the one in
    /// use, is put down, and only it (decision 123). A Curves eyedropper
    /// or marker is not Levels' to end.
    fn levels_switched_off(
        &mut self,
        in_use: Option<(ToolUse, ToolKind, Eyedropper)>,
        effects: &mut Vec<Effect>,
    ) {
        if let Some((used, ToolKind::Levels, _)) = in_use {
            self.act(Action::EndToolUse(used), effects);
        }
    }

    /// The button of an eyedropper: the one in use puts itself down, and
    /// only itself (`EndToolUse`, so the marker and a press are not touched,
    /// decision 123); another takes it up in its place (the session ends the
    /// old use). The eyedroppers and *On image* are one choice, so taking
    /// one up puts *On image* down.
    fn eyedropper_button(
        &mut self,
        panel: ToolKind,
        which: Eyedropper,
        in_use: Option<(ToolUse, ToolKind, Eyedropper)>,
        effects: &mut Vec<Effect>,
    ) {
        self.eyedropper_note = None;
        let action = match in_use {
            Some((used, kind, current)) if kind == panel && current == which => {
                Action::EndToolUse(used)
            }
            _ => {
                self.curve_tools.on_image = false;
                Action::BeginToolUse(SamplePurpose::Eyedropper(panel, which))
            }
        };
        self.act(action, effects);
    }

    /// The button of a conversion eyedropper (Task 11): the one in use puts
    /// itself down; another takes it up in its place (the session ends the
    /// old use: the eyedroppers are one choice). Not while Auto works: the
    /// session turns the use away and says why.
    fn conversion_dropper_button(
        &mut self,
        which: ConversionDropper,
        in_use: Option<(ToolUse, ConversionDropper)>,
        effects: &mut Vec<Effect>,
    ) {
        self.eyedropper_note = None;
        let action = match in_use {
            Some((used, current)) if current == which => Action::EndToolUse(used),
            _ => {
                self.curve_tools.on_image = false;
                Action::BeginToolUse(SamplePurpose::Conversion(which))
            }
        };
        self.act(action, effects);
    }

    /// The trim tool's buttons (Task 12): *Trim…* takes it up or puts it
    /// down (as Esc: nothing is kept), *No trim* puts the handles at the
    /// scan's edges, *Done* keeps the trim made.
    fn trim_button(&mut self, click: TrimClick, effects: &mut Vec<Effect>) {
        let (in_use, scan) = {
            let view = self.session.view();
            match &view.photo {
                Some(photo) => (
                    trim_in_use(&photo.tool_uses),
                    (photo.scan.level0.width, photo.scan.level0.height),
                ),
                None => return,
            }
        };
        match (click, in_use) {
            (TrimClick::Toggle, Some(used)) => {
                self.act(Action::EndToolUse(used), effects);
            }
            (TrimClick::Toggle, None) => {
                self.eyedropper_note = None;
                self.curve_tools.on_image = false;
                self.act(Action::BeginToolUse(SamplePurpose::Trim), effects);
            }
            (TrimClick::Reset, Some(used)) => {
                if let Some((held_use, held)) = &mut self.trim_held
                    && *held_use == used
                {
                    *held = crate::trim_tool::starting(None, scan);
                }
            }
            (TrimClick::Done, Some(_)) => self.commit_trim(effects),
            _ => {}
        }
    }

    /// Keeps the trim made: one undo step, and the tool is put down. A trim
    /// that is the whole scan is no trim; one that changes nothing is no
    /// step.
    fn commit_trim(&mut self, effects: &mut Vec<Effect>) {
        let (used, scan) = {
            let view = self.session.view();
            let Some(photo) = &view.photo else {
                return;
            };
            let Some(used) = trim_in_use(&photo.tool_uses) else {
                return;
            };
            (used, (photo.scan.level0.width, photo.scan.level0.height))
        };
        if let Some((held_use, held)) = self.trim_held.take()
            && held_use == used
        {
            let trim = crate::trim_tool::to_save(held, scan);
            self.act(
                Action::Edit(Box::new(move |doc: &mut EditDoc| doc.geometry.trim = trim)),
                effects,
            );
        }
        self.act(Action::EndToolUse(used), effects);
    }

    /// Enter keeps the trim made, unless a text field or a dialog wants
    /// the key (as Esc, decision 99). The key is taken, so a button that
    /// still has the keyboard does not take it for a click.
    fn enter(&mut self, ctx: &egui::Context, effects: &mut Vec<Effect>) {
        let free = self.version_dialog.is_none()
            && self.export_window.is_none()
            && !self.settings.any_open()
            && !ctx.egui_wants_keyboard_input()
            && !self.text_had_keyboard;
        let trimming = self
            .session
            .view()
            .photo
            .is_some_and(|photo| trim_in_use(&photo.tool_uses).is_some());
        if free && trimming && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            self.commit_trim(effects);
        }
    }

    /// The trim tool is put down when its panel is closed or gone.
    fn trim_panel_gone(&mut self, effects: &mut Vec<Effect>) {
        let used = {
            let view = self.session.view();
            view.photo.as_ref().and_then(|photo| {
                // A raw negative's tool lives in the Negative Conversion
                // panel, a raw positive's in Film Setup.
                let gone = match photo.state.doc().film.scan_type {
                    pe_engine::ScanType::RawNegative => {
                        // Folded, or switched off at its header.
                        !self.conversion_panel.open
                            || photo
                                .state
                                .doc()
                                .conversion
                                .as_ref()
                                .is_some_and(|conversion| !conversion.on)
                    }
                    pe_engine::ScanType::RawPositive => !self.film_setup_open,
                    pe_engine::ScanType::DevelopedPositive => true,
                };
                trim_in_use(&photo.tool_uses).filter(|_| gone)
            })
        };
        if let Some(used) = used {
            self.act(Action::EndToolUse(used), effects);
        }
    }

    /// The samples the session has found still wanted, each turned into an
    /// edit worked out on the document as it is now, or into what the
    /// eyedropper has to say (Task 12).
    fn take_samples(&mut self, ctx: &egui::Context, effects: &mut Vec<Effect>) {
        let taken = tools::take_samples(
            &mut self.session,
            effects,
            Instant::now(),
            &mut self.curve_tools,
        );
        match taken.note {
            NoteChange::Keep => {}
            NoteChange::Clear => self.eyedropper_note = None,
            NoteChange::Say(note) => self.eyedropper_note = Some(note),
        }
        // A point taken or added from the image is the panel's too: told
        // first, or the next frame takes it for a change from outside and
        // drops the selection (decision 113). The plot has the keyboard,
        // so the arrow keys nudge the point.
        for edit in &taken.made {
            self.curves.made(edit);
        }
        if let Some(index) = taken.selected {
            self.curves.editor.selected = Some(index);
            if let Some(id) = self.curves.plot_id {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
        }
    }

    /// Esc puts down the image tool in use and ends the drag that is open,
    /// so an Alt-drag's overlay goes off with it (what the drag has done so
    /// far stays, as one undo step). Not while a text field or a dialog
    /// wants the key (decision 99). A field's focus is cleared by egui on a
    /// plain Escape before `ui()` runs, so the guard uses `text_had_keyboard`,
    /// remembered from the end of the previous frame, as well as
    /// `egui_wants_keyboard_input`.
    fn escape(&mut self, ctx: &egui::Context, effects: &mut Vec<Effect>) {
        // Esc closes a settings window first, and goes no further, unless
        // some other text field has the keyboard.
        if self.settings.takes_escape()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.settings.close();
            return;
        }
        let free = self.version_dialog.is_none()
            && self.export_window.is_none()
            && !ctx.egui_wants_keyboard_input()
            && !self.text_had_keyboard;
        if !(free && ctx.input(|input| input.key_pressed(Key::Escape))) {
            return;
        }
        // Esc puts down the on-image button too.
        self.curve_tools.on_image = false;
        let (drag, tool) = {
            let view = self.session.view();
            match &view.photo {
                Some(photo) => (photo.drag, !photo.tool_uses.is_empty()),
                None => return,
            }
        };
        if tool {
            self.eyedropper_note = None;
        }
        for action in escape_actions(drag, tool) {
            self.act(action, effects);
        }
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
    fn display_read(&mut self, monitor: MonitorId, read: DisplayProfileRead) {
        if self.display.on_result(monitor, read) {
            let profile = self.display.profile().clone();
            eprintln!("Screen colour profile: {}", profile.description());
            self.viewer.set_display(profile);
        }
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

    /// The question being asked about versions, if any.
    fn version_question(&mut self, ctx: &egui::Context, effects: &mut Vec<Effect>) {
        let Some(dialog) = &mut self.version_dialog else {
            return;
        };
        let names: Vec<String> = self
            .session
            .view()
            .photo
            .as_ref()
            .map(|p| {
                p.state
                    .version_names()
                    .iter()
                    .map(|n| n.to_string())
                    .collect()
            })
            .unwrap_or_default();
        let is_new = matches!(dialog, VersionDialog::New(_));
        let (title, ok) = match dialog {
            VersionDialog::New(_) => ("New version", "Make it"),
            VersionDialog::Rename(..) => ("Rename version", "Rename"),
            VersionDialog::Delete(_) => ("Delete version", "Delete"),
        };
        let mut done: Option<bool> = None;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let can = match dialog {
                    VersionDialog::New(text) | VersionDialog::Rename(_, text) => {
                        ui.label(if is_new {
                            "A copy of the version shown now, under a new name:"
                        } else {
                            "New name:"
                        });
                        let edit = ui.text_edit_singleline(text);
                        // Enter first: egui reads `lost_focus` at the call,
                        // so asking for the keyboard back before it would
                        // hide the Enter that gave it up.
                        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            done = Some(usable(text));
                        } else {
                            edit.request_focus();
                        }
                        usable(text)
                    }
                    VersionDialog::Delete(i) => {
                        let name = names.get(*i).map(String::as_str).unwrap_or_default();
                        ui.label(format!(
                            "Delete the version \u{201c}{name}\u{201d}? Its edits and its undo \
                             history go with it."
                        ));
                        true
                    }
                };
                ui.horizontal(|ui| {
                    if ui.add_enabled(can, egui::Button::new(ok)).clicked() {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
        let Some(confirmed) = done else {
            return;
        };
        let dialog = self.version_dialog.take();
        if !confirmed {
            return;
        }
        let action = match dialog {
            Some(VersionDialog::New(name)) => Action::AddVersion(name),
            Some(VersionDialog::Rename(i, name)) => Action::RenameVersion(i, name),
            Some(VersionDialog::Delete(i)) => Action::DeleteVersion(i),
            None => return,
        };
        self.act(action, effects);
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
                    if step == CloseStep::AskExports {
                        if ui.button("Stop the export and close").clicked() {
                            answer = Some(Action::CancelExports);
                        }
                    } else if ui.button("Close without saving").clicked() {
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

/// Scrolls the panel column so the panel about to be drawn is at the top,
/// when a shortcut asked for it.
fn reveal_at(ui: &egui::Ui, asked: Option<PanelTarget>, panel: PanelTarget) {
    if asked == Some(panel) {
        let at = ui.cursor().min;
        ui.scroll_to_rect(
            egui::Rect::from_min_size(at, egui::vec2(1.0, 1.0)),
            Some(egui::Align::TOP),
        );
    }
}

/// How far the tool panels stop short of the scroll bar's strip. Things
/// at a panel's right edge reach past it (the Levels white handles by 5
/// points plus their outline, a curve's end point by half its 7-point
/// square), and anything past the edge is cut off (PC, 25 November).
const PANEL_RIGHT_GAP: i8 = 8;

/// The tool panels' scroll bar: solid (it has its own strip beside the
/// panels, so it never covers them) and always drawn, faintly when the
/// mouse is elsewhere.
fn panel_scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        dormant_background_opacity: 0.2,
        dormant_handle_opacity: 0.4,
        content_margin: egui::Margin {
            right: PANEL_RIGHT_GAP,
            ..egui::Margin::ZERO
        },
        ..egui::style::ScrollStyle::solid()
    }
}

/// Shows `path` selected in the system's file browser.
fn show_in_folder(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer reads "/select," and the quoted path as one switch, so
        // the argument is passed as it is, not quoted again as a whole.
        let _ = std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = path;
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

        // While a name is being typed, the keys belong to the text box.
        let dialog = self.version_dialog.is_some()
            || self.export_window.is_some()
            || self.settings.any_open();
        // A text field that has the keyboard keeps Shift+\ and `\` too.
        let typing = dialog || ctx.text_edit_focused();
        let mut commands = if dialog {
            Vec::new()
        } else {
            ctx.input_mut(|input| take_commands_while(input, typing))
        };
        // Holding `\` shows the before picture: a key held, read each
        // frame, not a command.
        let before_held = ctx.input(|input| self.held_key.update(input, typing));
        commands.extend(self.toolbar(ui, &mut effects));
        if commands.contains(&Command::Open) {
            self.open_dialog(&mut effects);
        }
        if commands.contains(&Command::Export) {
            self.open_export_window();
        }
        self.export_window(&ctx, &mut effects);
        // Before the photo is drawn, so a turn is shown (and re-fitted) at
        // once.
        for command in &commands {
            if let Command::ShowPanel(target) = command {
                self.show_panel(&ctx, *target);
            }
        }
        for action in commands.iter().copied().filter_map(action_for) {
            self.act(action, &mut effects);
        }
        // Escape before the replies are taken in (S2-I1): a tool ended this
        // frame is gone when its sample arrives, so the session's checks
        // turn the sample away instead of making it an edit.
        self.escape(&ctx, &mut effects);
        self.enter(&ctx, &mut effects);
        // And a press on the photo that has ended (the button is up, or the
        // channel was changed) before the replies are taken in, for the
        // same reason: its reply must not become a point (S2-M3).
        let press_ended = self.end_curve_press(&ctx, &mut effects);
        effects.extend(self.session.pump(Instant::now()));
        // Samples that have come, before anything else this frame can
        // change the document they are turned into an edit of.
        self.take_samples(&ctx, &mut effects);
        self.banners(ui, &mut effects);
        self.close_dialog(&ctx, &mut effects);
        self.version_question(&ctx, &mut effects);
        // The release that ends a press with the on-image button is a click
        // on the photo, and egui takes the keyboard from the plot for a
        // click anywhere else: the plot keeps it (decision 125).
        let keep_plot_keyboard = press_ended && self.plot_has_keyboard(&ctx);
        self.tool_panels(ui, keep_plot_keyboard, &mut effects);
        self.trim_panel_gone(&mut effects);
        self.thumbnail_strip(ui, &ctx, &mut effects);

        let mut histogram_wanted = None;
        let mut pressed_for = None;
        let mut pressed_conversion = None;
        let mut missed_picture = false;
        let mut curve_press = None;
        let mut hover = None;
        let mut span = 0.0;
        let mut photo_open = false;
        let overlay = self.clip.overlay().clipping;
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(BACKGROUND))
            .show(ui, |ui| {
                let view = self.session.view();
                match &view.photo {
                    // Auto is working out the first conversion: the grey of
                    // the empty viewer, not the orange negative (call C9).
                    Some(photo) if photo.working == Some(AutoMode::Start) => {
                        self.trim_held = None;
                        self.viewer.clear(self.session.worker());
                        ui.centered_and_justified(|ui| {
                            ui.label(RichText::new("Working out the conversion\u{2026}").weak());
                        });
                    }
                    Some(photo) => {
                        // The trim tool's held trim: started from the saved
                        // one (or the scan's edges) when the use begins,
                        // gone with it.
                        let scan = (photo.scan.level0.width, photo.scan.level0.height);
                        match (trim_in_use(&photo.tool_uses), &self.trim_held) {
                            (None, _) => self.trim_held = None,
                            (Some(used), Some((held, _))) if *held == used => {}
                            (Some(used), _) => {
                                let saved = photo.state.doc().geometry.trim;
                                self.trim_held =
                                    Some((used, crate::trim_tool::starting(saved, scan)));
                            }
                        }
                        // The on-image tool works while the Curves panel is
                        // open.
                        let on_image = self.curve_tools.on_image && self.curves.panel.open;
                        let out = self.viewer.show(
                            ui,
                            photo,
                            self.session.worker(),
                            &commands,
                            image_tool(&photo.tool_uses, on_image),
                            ViewOptions {
                                clipping: overlay,
                                held: before_held,
                                trim: self.trim_held.map(|(_, trim)| trim),
                            },
                        );
                        if let (Some(trim), Some((_, held))) = (out.trim, &mut self.trim_held) {
                            *held = trim;
                        }
                        histogram_wanted = out.wanted;
                        missed_picture = out.missed;
                        let eyedropper = eyedropper_in_use(&photo.tool_uses);
                        // A press on the photo with an eyedropper in use:
                        // sample there, at the level on screen.
                        pressed_for = out.click.zip(eyedropper);
                        // Or with a conversion eyedropper: the film base
                        // at the level 0 source pixel of the whole scan,
                        // black and white at the level on screen.
                        pressed_conversion = conversion_dropper_in_use(&photo.tool_uses)
                            .zip(out.click)
                            .and_then(|((use_id, which), click)| {
                                // The base is placed on the whole scan; no
                                // source pixel, no press.
                                let (level, at) = match which {
                                    ConversionDropper::Base => (0, out.click_source?),
                                    _ => (click.level, click.at),
                                };
                                Some((use_id, which, level, at))
                            });
                        // Or with the on-image tool: a curve point.
                        curve_press = out.click.filter(|_| eyedropper.is_none() && on_image);
                        hover = out.hover;
                        span = out.span;
                        photo_open = true;
                    }
                    None => {
                        self.trim_held = None;
                        self.viewer.clear(self.session.worker());
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new("No photo open. Open a scan, or drop a TIFF here.")
                                    .weak(),
                            );
                        });
                    }
                }
            });

        if let Some((click, (tool_use, panel, which))) = pressed_for {
            let action = Action::Sample {
                tool_use,
                purpose: SamplePurpose::Eyedropper(panel, which),
                level: click.level,
                at: click.at,
            };
            self.act(action, &mut effects);
        }

        if let Some((tool_use, which, level, at)) = pressed_conversion {
            let action = Action::Sample {
                tool_use,
                purpose: SamplePurpose::Conversion(which),
                level,
                at,
            };
            self.act(action, &mut effects);
        }

        if missed_picture {
            self.act(Action::Refused(tools::OFF_PICTURE), &mut effects);
        }

        self.curve_tools_frame(&ctx, photo_open, curve_press, hover, span, &mut effects);

        // The visible tiles of a document have all arrived: its histogram,
        // if the session hasn't it already (Task 10).
        if let Some(of) = histogram_wanted {
            self.session.want_histogram(of);
        }
        self.debug_readout(&ctx, frame);

        self.settings.note_focus(&ctx);
        self.text_had_keyboard = ctx.text_edit_focused();
        // Something under way is looked at again soon.
        let view = self.session.view();
        let busy = view.loading.is_some()
            || view.queue.busy
            || view
                .photo
                .as_ref()
                .is_some_and(|p| p.autosave_armed || p.working.is_some());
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
                Effect::DisplayProfileRead { monitor, read } => {
                    self.display_read(monitor, read);
                    ctx.request_repaint();
                }
                Effect::Sampled { .. } => {}
                Effect::DestinationChecked {
                    dest,
                    result,
                    room_to_keep,
                } => {
                    if let Some(window) = &mut self.export_window {
                        self.export_window_reply =
                            window.destination_checked(&dest, result, room_to_keep);
                    }
                    ctx.request_repaint();
                }
            }
        }
    }
}

/// What the export window asks for this frame: what the user pressed, or
/// else the worker's answer that arrived for it.
fn window_choice(
    shown: Option<ExportWindowResult>,
    reply: &mut Option<ExportWindowResult>,
) -> Option<ExportWindowResult> {
    match shown {
        // Closing wins: an answer arriving in the same frame is dropped.
        Some(ExportWindowResult::Close) => {
            *reply = None;
            Some(ExportWindowResult::Close)
        }
        // A press first; an answer waiting is used next frame.
        Some(pressed) => Some(pressed),
        None => reply.take(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_scroll_bar_has_its_own_strip_and_always_shows() {
        let style = panel_scroll_style();
        // Not floating: the bar takes space beside the panels rather than
        // widening over them (it covered the curve's white end point).
        assert!(!style.floating);
        assert!(style.bar_width > 0.0);
        // Drawn even when the mouse is away from it.
        assert!(style.dormant_handle_opacity > 0.0);
        // Room on the right for the Levels white handles (5 points and
        // a 1-point outline past their strip): they were cut in half.
        assert!(style.content_margin.right >= 6);
    }

    #[test]
    fn closing_the_export_window_wins_over_an_answer_arriving() {
        use crate::session::ExportRequest;
        use pe_engine::{Destination, ExportFormat, ExportSize, ExportSpec, OutputProfile};
        let request = ExportRequest {
            spec: ExportSpec {
                format: ExportFormat::Jpeg { quality: 90 },
                size: ExportSize::Original,
                profile: OutputProfile::Srgb,
            },
            details: Default::default(),
            include_details: false,
            dest: PathBuf::from("/exports/a.jpg"),
            expected: Destination::Absent,
        };
        // The user closes the window in the frame an answer is waiting.
        let mut reply = Some(ExportWindowResult::Export(request.clone()));
        let chosen = window_choice(Some(ExportWindowResult::Close), &mut reply);
        assert!(
            matches!(chosen, Some(ExportWindowResult::Close)),
            "{chosen:?}"
        );
        assert!(reply.is_none());
        // With nothing pressed, the answer goes ahead.
        let mut reply = Some(ExportWindowResult::Export(request));
        let chosen = window_choice(None, &mut reply);
        assert!(
            matches!(chosen, Some(ExportWindowResult::Export(_))),
            "{chosen:?}"
        );
        assert!(reply.is_none());
    }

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
            Command::ToggleSplit,
            Command::ShowPanel(PanelTarget::Levels),
        ] {
            assert!(action_for(view_only).is_none(), "{view_only:?}");
        }
    }

    #[test]
    fn the_computer_reports_its_memory() {
        assert!(total_ram() >= 1024 * 1024 * 1024);
    }
}

#[cfg(test)]
#[path = "app/review_mac_crosscheck.rs"]
mod review_mac_crosscheck;
