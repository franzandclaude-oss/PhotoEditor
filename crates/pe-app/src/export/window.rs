//! The export window (plan, Task 16): a preset, or the format, size and
//! profile by hand; the details; where to; and Export.

use crate::export::dialog::{default_export_folder, initial_meta};
use crate::export::presets::{ExportPreset, builtin_presets, default_filename};
use crate::session::{ExportRequest, PhotoView};
use crate::worker::{ExportPresetAnswer, Job, PhotoId};
use eframe::egui::{self, Align2, ComboBox, DragValue, RichText};
use pe_engine::{
    Destination, DestinationNow, EditDoc, EngineError, ExportFormat, ExportSize, ExportSpec,
    OutputProfile, ResolvedExport, Scan, SourceStamp, check_export,
};
use pe_io::{ExportMeta, parse_filename};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Numbers the requests about presets, across windows, so that an answer
/// meant for an earlier window is never taken for a later one's.
static PRESET_TOKENS: AtomicU64 = AtomicU64::new(1);

/// A save of a preset that is out with the worker: what it was about, and
/// the name saved.
struct SavingPreset {
    token: u64,
    name: String,
    about: About,
}

/// The window's state while it is open.
pub struct ExportWindow {
    /// The last list known: the built-ins until the worker has listed.
    presets: Vec<ExportPreset>,
    presets_dir: PathBuf,
    /// The list has still to be asked for.
    list_wanted: bool,
    /// The newest list asked for and not yet answered. Cleared when a save
    /// brings the list, so that an older listing can't undo it.
    list_token: Option<u64>,
    saving: Option<SavingPreset>,
    /// The preset last chosen.
    chosen: usize,
    spec: ExportSpec,
    suffix: String,
    folder: PathBuf,
    file_name: String,
    details: ExportMeta,
    include_details: bool,
    /// The details were guessed from the file name.
    guessed: bool,
    /// Waiting for the worker to say what is at this destination (S2-F1).
    checking: Option<PathBuf>,
    /// Asking "Replace <name>?" about this file, the one the worker found.
    confirm_replace: Option<SourceStamp>,
    new_preset_name: String,
    /// A line the window shows, with what it was said about, and the
    /// preset name it is about, if it is about one.
    message: Option<(String, About, Option<String>)>,
    scan: PathBuf,
    /// The opening of the photo the window was opened for.
    photo: PhotoId,
    version_name: String,
    version_count: usize,
    /// The photo's channels after tone when last looked at.
    channels_seen: u8,
}

/// What a line in the window is about: the name, the folder and the
/// settings (format, size, profile). When any of them changes the line no
/// longer applies and goes. The name is as it will be used, without the
/// spaces around it.
#[derive(Clone, PartialEq)]
struct About {
    folder: PathBuf,
    file_name: String,
    spec: ExportSpec,
    suffix: String,
}

/// What the window asks for.
#[derive(Debug)]
pub enum ExportWindowResult {
    /// Make `folder` and say what is at `dest` (on the worker, S2-F1);
    /// the answer goes to [`ExportWindow::destination_checked`].
    CheckDestination {
        folder: PathBuf,
        dest: PathBuf,
    },
    Export(ExportRequest),
    /// List the presets in `dir` (on the worker); the answer goes to
    /// [`ExportWindow::preset_answers`].
    ListPresets {
        dir: PathBuf,
        token: u64,
    },
    /// Save `preset` in `dir` (on the worker); the answer goes to
    /// [`ExportWindow::preset_answers`].
    SavePreset {
        dir: PathBuf,
        token: u64,
        preset: ExportPreset,
    },
    Close,
}

impl ExportWindowResult {
    /// The worker job for a request about presets; none for anything else.
    pub fn into_job(self) -> Option<Job> {
        match self {
            ExportWindowResult::ListPresets { dir, token } => {
                Some(Job::ListExportPresets { dir, token })
            }
            ExportWindowResult::SavePreset { dir, token, preset } => {
                Some(Job::SaveExportPreset { dir, token, preset })
            }
            _ => None,
        }
    }
}

/// The photo an export is made from, as the window sees it: its scan and
/// its document now.
#[derive(Clone, Copy, Debug)]
pub struct ExportPhoto<'a> {
    scan: &'a Scan,
    doc: &'a EditDoc,
}

impl<'a> ExportPhoto<'a> {
    /// The photo shown in `photo`.
    pub fn of(photo: &PhotoView<'a>) -> Self {
        ExportPhoto {
            scan: photo.scan,
            doc: photo.state.doc(),
        }
    }

    /// Its width and height as exported (the kept part, turned), and its channels after
    /// tone (A2): a colour photo made black-and-white has one, a toned
    /// grey scan three.
    pub fn image(&self) -> (u32, u32, u8) {
        let level = &self.scan.level0;
        let scan = (level.width, level.height);
        let (w, h) = self.doc.geometry.placed(scan, 0, scan).output_size();
        (w, h, self.doc.tone.output_channels(level.channels))
    }

    /// A grey scan made colour by toning.
    fn is_toned_grey(&self) -> bool {
        self.scan.level0.channels == 1 && self.image().2 == 3
    }

    /// What `spec` would export, or why it can't ([`check_export`]: the
    /// same check the session and the export itself make).
    pub fn check(&self, spec: &ExportSpec) -> Result<ResolvedExport, EngineError> {
        check_export(spec, self.scan, self.doc)
    }
}

/// The profiles the window offers a TIFF of a photo with `channels`
/// channels.
pub fn profile_choices(channels: u8) -> Vec<OutputProfile> {
    let mut choices = vec![
        OutputProfile::Source,
        OutputProfile::Srgb,
        OutputProfile::AdobeRgb,
        OutputProfile::ProPhoto,
        OutputProfile::DisplayP3,
    ];
    if channels == 1 {
        choices.push(OutputProfile::GrayGamma22);
    }
    choices
}

/// What the window calls profile `p` for `photo`. "The scan's own" says
/// Adobe RGB where that is what it will be: a toned grey scan (call C3).
pub fn profile_label(p: &OutputProfile, photo: ExportPhoto<'_>) -> String {
    match p {
        OutputProfile::Source if photo.is_toned_grey() => {
            "The scan's own (Adobe RGB, as it is toned)".into()
        }
        OutputProfile::Source => "The scan's own".into(),
        OutputProfile::Srgb => "sRGB".into(),
        OutputProfile::AdobeRgb => "Adobe RGB".into(),
        OutputProfile::ProPhoto => "ProPhoto RGB".into(),
        OutputProfile::DisplayP3 => "Display P3".into(),
        OutputProfile::GrayGamma22 => "Greyscale, gamma 2.2".into(),
        OutputProfile::Custom { name, .. } => name.clone(),
    }
}

impl ExportWindow {
    /// Opens the window for the photo shown in `photo`.
    pub fn new(photo: &PhotoView<'_>, presets_dir: PathBuf) -> Self {
        // The built-ins now; the user's come from the worker.
        let presets = builtin_presets();
        let scan = photo.state.scan_path.clone();
        let names = photo.state.version_names();
        let version_name = names
            .get(photo.state.current_version())
            .map(|n| n.to_string())
            .unwrap_or_default();
        let stem = scan
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (details, guessed) = initial_meta(
            photo.state.export_meta(),
            &photo.remembered.meta,
            &parse_filename(&stem),
        );
        let first = presets[0].clone();
        let mut window = ExportWindow {
            presets_dir,
            list_wanted: true,
            list_token: None,
            saving: None,
            chosen: 0,
            spec: first.spec.clone(),
            suffix: first.suffix.clone(),
            folder: default_export_folder(&scan, photo.remembered),
            file_name: String::new(),
            // Off until details have been filled in for this folder.
            include_details: !photo.remembered.meta.is_empty(),
            details,
            guessed,
            checking: None,
            confirm_replace: None,
            new_preset_name: String::new(),
            message: None,
            version_count: names.len(),
            version_name,
            scan,
            photo: photo.state.photo,
            channels_seen: ExportPhoto::of(photo).image().2,
            presets,
        };
        window.rename();
        window
    }

    /// The file name for the current settings.
    fn rename(&mut self) {
        let preset = ExportPreset {
            name: String::new(),
            spec: self.spec.clone(),
            suffix: self.suffix.clone(),
            builtin: false,
        };
        self.file_name =
            default_filename(&self.scan, &self.version_name, self.version_count, &preset);
    }

    /// The scan the window was opened for.
    pub fn scan(&self) -> &Path {
        &self.scan
    }

    /// Whether the window belongs to `photo`, as it is open now: the same
    /// opening, not only the same file. The same file opened again (a
    /// reload) is another photo, and the answer to a check asked for the
    /// old one never comes.
    pub fn is_for(&self, photo: &PhotoView<'_>) -> bool {
        photo.state.photo == self.photo
    }

    fn dest(&self) -> PathBuf {
        self.folder.join(self.file_name.trim())
    }

    /// The settings now.
    pub fn spec(&self) -> &ExportSpec {
        &self.spec
    }

    /// Sets the settings, as choosing them would. For tests.
    #[doc(hidden)]
    pub fn set_spec(&mut self, spec: ExportSpec) {
        self.spec = spec;
    }

    /// Follows the photo while the window is open: when it goes from one
    /// channel after tone to three (black-and-white switched off, or
    /// toning on), Gray Gamma 2.2, no longer offered, goes back to the
    /// scan's own. Nothing else is changed, so a preset or first setting
    /// the photo can't use stays, and the window says why. Called on every
    /// frame the window is drawn.
    pub fn follow_photo(&mut self, photo: ExportPhoto<'_>) {
        let now = photo.image().2;
        if self.channels_seen == 1 && now == 3 && self.spec.profile == OutputProfile::GrayGamma22 {
            self.spec.profile = OutputProfile::Source;
        }
        self.channels_seen = now;
    }

    /// Drops the line if what it was about has changed.
    #[doc(hidden)]
    pub fn forget_stale_message(&mut self) {
        if self.message().is_none() {
            self.message = None;
        }
    }

    /// Draws the window for `photo`, the photo it was opened for.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        photo: ExportPhoto<'_>,
    ) -> Option<ExportWindowResult> {
        // A line about something since changed goes for good, so changing
        // it back doesn't bring the line back.
        self.forget_stale_message();
        let mut result = None;
        let mut open = true;
        egui::Window::new("Export")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                if self.confirm_replace.is_some() {
                    result = self.replace_question(ui);
                } else {
                    result = self.settings(ui, photo);
                }
            });
        if !open {
            result = Some(ExportWindowResult::Close);
        }
        result.or_else(|| self.take_preset_request())
    }

    /// The request for the preset list, once, as the window opens.
    #[doc(hidden)]
    pub fn take_preset_request(&mut self) -> Option<ExportWindowResult> {
        if !std::mem::take(&mut self.list_wanted) {
            return None;
        }
        let token = PRESET_TOKENS.fetch_add(1, Ordering::Relaxed);
        self.list_token = Some(token);
        Some(ExportWindowResult::ListPresets {
            dir: self.presets_dir.clone(),
            token,
        })
    }

    /// Takes the worker's answers about presets: a list only if it is the
    /// newest asked for, a save's message only if it is the one out (the
    /// list a save ends with is taken from any window's). Until then the
    /// window shows the last list it knew.
    pub fn preset_answers(&mut self, answers: Vec<ExportPresetAnswer>) {
        for answer in answers {
            match answer {
                ExportPresetAnswer::Listed { token, presets } => {
                    if self.list_token != Some(token) {
                        continue;
                    }
                    self.list_token = None;
                    // A list that couldn't be read leaves the one known.
                    if let Ok(presets) = presets {
                        self.set_presets(presets);
                    }
                }
                ExportPresetAnswer::Saved { token, result } => {
                    let Some(saving) = self.saving.take_if(|s| s.token == token) else {
                        // A save made from an earlier window: its message
                        // is not this window's, but the list it ends with
                        // is what is on disk, and newer than any asked for
                        // before it.
                        if let Ok(presets) = result {
                            self.list_token = None;
                            self.set_presets(presets);
                        }
                        continue;
                    };
                    // A failure is about the name that was tried; a save
                    // that worked is about the window as a whole.
                    let mut about_name = Some(saving.name.clone());
                    let text = match result {
                        Ok(presets) => {
                            about_name = None;
                            // This list is newer than any asked for before.
                            self.list_token = None;
                            self.set_presets(presets);
                            if let Some(i) = self.presets.iter().position(|p| p.name == saving.name)
                            {
                                self.chosen = i;
                            }
                            if self.new_preset_name.trim() == saving.name {
                                self.new_preset_name.clear();
                            }
                            format!("Saved the preset \u{201c}{}\u{201d}.", saving.name)
                        }
                        Err(err) => format!("Couldn't save the preset: {err}."),
                    };
                    // About the window as it was when Save was pressed.
                    self.message = Some((text, saving.about, about_name));
                }
            }
        }
    }

    /// Shows `presets`, keeping the one chosen if it is still there.
    fn set_presets(&mut self, presets: Vec<ExportPreset>) {
        let chosen = self.presets.get(self.chosen).map(|p| p.name.clone());
        self.presets = presets;
        if let Some(i) = chosen.and_then(|n| self.presets.iter().position(|p| p.name == n)) {
            self.chosen = i;
        }
    }

    /// Tests: the names of the presets shown.
    #[doc(hidden)]
    pub fn preset_names(&self) -> Vec<String> {
        self.presets.iter().map(|p| p.name.clone()).collect()
    }

    /// Tests: `name` typed in the preset name box.
    #[doc(hidden)]
    pub fn set_preset_name(&mut self, name: &str) {
        self.new_preset_name = name.to_string();
    }

    /// Tests: *Save as preset* pressed with `name` typed.
    #[doc(hidden)]
    pub fn press_save_preset(&mut self, name: &str) -> Option<ExportWindowResult> {
        self.new_preset_name = name.to_string();
        self.save_clicked()
    }

    /// Whether *Save as preset* can be pressed: not while a save is out.
    #[doc(hidden)]
    pub fn save_button_enabled(&self) -> bool {
        self.saving.is_none()
    }

    /// Save as preset pressed: the worker saves it, and the answer comes
    /// back to [`Self::preset_answers`]. One save at a time.
    fn save_clicked(&mut self) -> Option<ExportWindowResult> {
        if self.saving.is_some() {
            return None;
        }
        let preset = ExportPreset {
            name: self.new_preset_name.trim().to_string(),
            spec: self.spec.clone(),
            suffix: self.suffix.clone(),
            builtin: false,
        };
        let token = PRESET_TOKENS.fetch_add(1, Ordering::Relaxed);
        self.saving = Some(SavingPreset {
            token,
            name: preset.name.clone(),
            about: self.about(),
        });
        Some(ExportWindowResult::SavePreset {
            dir: self.presets_dir.clone(),
            token,
            preset,
        })
    }

    fn replace_question(&mut self, ui: &mut egui::Ui) -> Option<ExportWindowResult> {
        ui.label(format!(
            "Replace {}? The file there now is kept beside the new one, with .replaced added to its name.",
            self.file_name.trim()
        ));
        let mut result = None;
        ui.horizontal(|ui| {
            if ui.button("Replace").clicked() {
                result = self.replace_clicked();
            }
            if ui.button("Cancel").clicked() {
                self.confirm_replace = None;
            }
        });
        result
    }

    /// Replace pressed: export, agreeing to replace the file the worker
    /// found there, and only that file (S2-F1).
    fn replace_clicked(&mut self) -> Option<ExportWindowResult> {
        let stamp = self.confirm_replace.take()?;
        Some(ExportWindowResult::Export(
            self.request(Destination::Confirmed(stamp)),
        ))
    }

    fn request(&self, expected: Destination) -> ExportRequest {
        ExportRequest {
            spec: self.spec.clone(),
            details: self.details.clone(),
            include_details: self.include_details,
            dest: self.dest(),
            expected,
        }
    }

    /// The worker's answer to [`ExportWindowResult::CheckDestination`].
    pub fn destination_checked(
        &mut self,
        dest: &Path,
        result: Result<DestinationNow, String>,
        room_to_keep: bool,
    ) -> Option<ExportWindowResult> {
        // Only the answer for what is being asked about now.
        if self.checking.as_deref() != Some(dest) {
            return None;
        }
        self.checking = None;
        if dest != self.dest() {
            return None;
        }
        match result {
            Ok(DestinationNow::Absent) => Some(ExportWindowResult::Export(
                self.request(Destination::Absent),
            )),
            Ok(DestinationNow::Present(stamp)) if room_to_keep => {
                self.confirm_replace = Some(stamp);
                None
            }
            Ok(DestinationNow::Present(_)) => {
                self.say(EngineError::TooManyKept(dest.to_path_buf()).to_string());
                None
            }
            Ok(DestinationNow::Unusable(why)) | Err(why) => {
                self.say(why);
                None
            }
        }
    }

    /// Tests: where to export, as if chosen.
    #[doc(hidden)]
    pub fn set_destination(&mut self, folder: &Path, file_name: &str) {
        self.folder = folder.to_path_buf();
        self.file_name = file_name.to_string();
    }

    /// Tests: *Export* pressed.
    #[doc(hidden)]
    pub fn press_export(&mut self) -> Option<ExportWindowResult> {
        self.export_clicked()
    }

    /// Tests: *Replace* pressed, while the window asks.
    #[doc(hidden)]
    pub fn press_replace(&mut self) -> Option<ExportWindowResult> {
        self.replace_clicked()
    }

    /// Tests: the message the window shows, if any.
    #[doc(hidden)]
    pub fn message(&self) -> Option<&str> {
        self.message
            .as_ref()
            .filter(|(_, about, name)| {
                *about == self.about()
                    && name
                        .as_ref()
                        .is_none_or(|name| *name == self.new_preset_name.trim())
            })
            .map(|(text, _, _)| text.as_str())
    }

    fn about(&self) -> About {
        About {
            folder: self.folder.clone(),
            file_name: self.file_name.trim().to_string(),
            spec: self.spec.clone(),
            suffix: self.suffix.clone(),
        }
    }

    /// Shows `text`, about the name and settings as they are now.
    fn say(&mut self, text: String) {
        self.message = Some((text, self.about(), None));
    }

    fn settings(
        &mut self,
        ui: &mut egui::Ui,
        photo: ExportPhoto<'_>,
    ) -> Option<ExportWindowResult> {
        self.follow_photo(photo);
        let image = photo.image();
        let mut changed_format = false;
        // Checked once a frame, after the settings above may have changed,
        // for the size line and the Export button.
        let mut checked = None;
        egui::Grid::new("export_settings")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label("Preset");
                self.chosen = self.chosen.min(self.presets.len().saturating_sub(1));
                let shown = self
                    .presets
                    .get(self.chosen)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                let mut picked = None;
                ComboBox::from_id_salt("export_preset")
                    .selected_text(shown)
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for (i, p) in self.presets.iter().enumerate() {
                            if ui.selectable_label(i == self.chosen, &p.name).clicked() {
                                picked = Some(i);
                            }
                        }
                    });
                if let Some(i) = picked {
                    self.chosen = i;
                    self.spec = self.presets[i].spec.clone();
                    self.suffix = self.presets[i].suffix.clone();
                    changed_format = true;
                }
                ui.end_row();

                ui.label("Format");
                ui.horizontal(|ui| {
                    let tiff = matches!(self.spec.format, ExportFormat::Tiff { .. });
                    if ui.selectable_label(tiff, "TIFF").clicked() && !tiff {
                        self.spec.format = ExportFormat::Tiff {
                            sixteen_bit: true,
                            lzw: true,
                        };
                        changed_format = true;
                    }
                    if ui.selectable_label(!tiff, "JPEG").clicked() && tiff {
                        self.spec.format = ExportFormat::Jpeg { quality: 90 };
                        changed_format = true;
                    }
                    match &mut self.spec.format {
                        ExportFormat::Tiff { sixteen_bit, lzw } => {
                            ui.checkbox(sixteen_bit, "16-bit");
                            ui.checkbox(lzw, "Compressed (LZW)");
                        }
                        ExportFormat::Jpeg { quality } => {
                            ui.label("Quality");
                            ui.add(DragValue::new(quality).range(1..=100));
                        }
                    }
                });
                ui.end_row();

                ui.label("Size");
                ui.horizontal(|ui| {
                    let (w, h) = (image.0, image.1);
                    let kind = match self.spec.size {
                        ExportSize::Original => 0,
                        ExportSize::LongEdgePx(_) => 1,
                        ExportSize::Print { .. } => 2,
                    };
                    if ui.selectable_label(kind == 0, "Full size").clicked() {
                        self.spec.size = ExportSize::Original;
                    }
                    if ui.selectable_label(kind == 1, "Long edge").clicked() && kind != 1 {
                        self.spec.size = ExportSize::LongEdgePx(w.max(h).min(2048));
                    }
                    if ui.selectable_label(kind == 2, "Print").clicked() && kind != 2 {
                        self.spec.size = ExportSize::Print {
                            long_edge_mm: 200.0,
                            ppi: 300.0,
                        };
                    }
                    match &mut self.spec.size {
                        ExportSize::Original => {}
                        ExportSize::LongEdgePx(n) => {
                            ui.add(DragValue::new(n).range(1..=100_000).suffix(" px"));
                        }
                        ExportSize::Print { long_edge_mm, ppi } => {
                            ui.add(
                                DragValue::new(long_edge_mm)
                                    .range(1.0..=5000.0)
                                    .suffix(" mm"),
                            );
                            ui.label("at");
                            ui.add(DragValue::new(ppi).range(1.0..=10_000.0).suffix(" ppi"));
                        }
                    }
                });
                ui.end_row();

                ui.label("Colour profile");
                let jpeg = matches!(self.spec.format, ExportFormat::Jpeg { .. });
                if jpeg {
                    ui.label("sRGB (JPEGs are always sRGB)");
                } else {
                    let choices = profile_choices(image.2);
                    ComboBox::from_id_salt("export_profile")
                        .selected_text(profile_label(&self.spec.profile, photo))
                        .show_ui(ui, |ui| {
                            for c in choices {
                                let label = profile_label(&c, photo);
                                ui.selectable_value(&mut self.spec.profile, c, label);
                            }
                        });
                }
                ui.end_row();

                ui.label("");
                self.follow_photo(photo);
                let check = photo.check(&self.spec);
                match &check {
                    Ok(r) => {
                        ui.label(RichText::new(format!("{} × {} pixels", r.width, r.height)).weak())
                    }
                    Err(err) => ui.colored_label(ui.visuals().warn_fg_color, err.to_string()),
                };
                checked = Some(check.is_ok());
                ui.end_row();
            });
        if changed_format {
            self.rename();
        }

        ui.separator();
        ui.label(RichText::new("Details").strong());
        if self.guessed {
            ui.label(RichText::new("Suggested from the file name. Check before exporting.").weak());
        }
        let mut edited = false;
        egui::Grid::new("export_details")
            .num_columns(2)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                for (label, field) in [
                    ("Film", &mut self.details.film_stock),
                    ("Camera", &mut self.details.camera),
                    ("Place", &mut self.details.location),
                    ("Copyright", &mut self.details.copyright),
                ] {
                    ui.label(label);
                    let mut text = field.clone().unwrap_or_default();
                    if ui
                        .add(egui::TextEdit::singleline(&mut text).desired_width(260.0))
                        .changed()
                    {
                        *field = (!text.is_empty()).then_some(text);
                        edited = true;
                    }
                    ui.end_row();
                }
            });
        if edited {
            self.guessed = false;
            if !self.details.is_empty() {
                self.include_details = true;
            }
        }
        ui.checkbox(
            &mut self.include_details,
            "Include these details in the file",
        );

        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Save to");
            ui.label(RichText::new(self.folder.display().to_string()).weak());
            if ui.button("Choose…").clicked()
                && let Some(folder) = rfd::FileDialog::new()
                    .set_title("Export to")
                    .set_directory(&self.folder)
                    .pick_folder()
            {
                self.folder = folder;
            }
        });
        ui.horizontal(|ui| {
            ui.label("File name");
            ui.add(egui::TextEdit::singleline(&mut self.file_name).desired_width(300.0));
        });

        let mut save_asked = None;
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_preset_name)
                    .hint_text("Preset name")
                    .desired_width(160.0),
            );
            // Greyed while a save is out, as Export is while it checks.
            let free = self.save_button_enabled();
            if ui
                .add_enabled(free, egui::Button::new("Save as preset"))
                .clicked()
            {
                save_asked = self.save_clicked();
            }
            if !free {
                ui.label(RichText::new("Saving…").weak());
            }
        });
        if let Some(message) = self.message() {
            ui.label(RichText::new(message).weak());
        }

        ui.separator();
        let mut result = save_asked;
        ui.horizontal(|ui| {
            let ok = checked.unwrap_or_else(|| photo.check(&self.spec).is_ok())
                && !self.file_name.trim().is_empty()
                && self.checking.is_none();
            if ui.add_enabled(ok, egui::Button::new("Export")).clicked() {
                result = self.export_clicked();
            }
            if self.checking.is_some() {
                ui.label(RichText::new("Checking…").weak());
            }
            if ui.button("Cancel").clicked() {
                result = Some(ExportWindowResult::Close);
            }
        });
        result
    }

    /// Export pressed: no file work here (R-C6, B6). The worker makes the
    /// folder and says what is at the name; the answer comes back to
    /// [`Self::destination_checked`], which exports, asks before replacing,
    /// or says why not (the scan itself, a folder, a broken link).
    fn export_clicked(&mut self) -> Option<ExportWindowResult> {
        if self.checking.is_some() {
            return None;
        }
        let dest = self.dest();
        self.message = None;
        self.checking = Some(dest.clone());
        Some(ExportWindowResult::CheckDestination {
            folder: self.folder.clone(),
            dest,
        })
    }
}
