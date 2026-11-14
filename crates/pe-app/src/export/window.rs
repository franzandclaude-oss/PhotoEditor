//! The export window (plan, Task 16): a preset, or the format, size and
//! profile by hand; the details; where to; and Export.

use crate::export::dialog::{default_export_folder, initial_meta};
use crate::export::presets::{ExportPreset, default_filename, load_presets, save_preset};
use crate::session::{ExportRequest, PhotoView};
use eframe::egui::{self, Align2, ComboBox, DragValue, RichText};
use pe_engine::{ExportFormat, ExportSize, ExportSpec, OutputProfile, resolve_export};
use pe_io::{ExportMeta, parse_filename};
use std::path::{Path, PathBuf};

/// The window's state while it is open.
pub struct ExportWindow {
    presets: Vec<ExportPreset>,
    presets_dir: PathBuf,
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
    /// Asking "Replace <name>?".
    confirm_replace: bool,
    new_preset_name: String,
    message: Option<String>,
    scan: PathBuf,
    version_name: String,
    version_count: usize,
}

/// What the window asks for.
pub enum ExportWindowResult {
    Export(ExportRequest),
    Close,
}

fn profile_label(p: &OutputProfile) -> String {
    match p {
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
        let presets = load_presets(&presets_dir);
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
            chosen: 0,
            spec: first.spec.clone(),
            suffix: first.suffix.clone(),
            folder: default_export_folder(&scan, photo.remembered),
            file_name: String::new(),
            // Off until details have been filled in for this folder.
            include_details: !photo.remembered.meta.is_empty(),
            details,
            guessed,
            confirm_replace: false,
            new_preset_name: String::new(),
            message: None,
            version_count: names.len(),
            version_name,
            scan,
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

    fn dest(&self) -> PathBuf {
        self.folder.join(self.file_name.trim())
    }

    /// Draws the window. `image`: the photo's size as it will be exported
    /// (turned) and its channels.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        image: (u32, u32, u8),
    ) -> Option<ExportWindowResult> {
        let mut result = None;
        let mut open = true;
        egui::Window::new("Export")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                if self.confirm_replace {
                    result = self.replace_question(ui);
                } else {
                    result = self.settings(ui, image);
                }
            });
        if !open {
            result = Some(ExportWindowResult::Close);
        }
        result
    }

    fn replace_question(&mut self, ui: &mut egui::Ui) -> Option<ExportWindowResult> {
        ui.label(format!(
            "Replace {}? The file there now is kept beside the new one, with .replaced added to its name.",
            self.file_name.trim()
        ));
        let mut result = None;
        ui.horizontal(|ui| {
            if ui.button("Replace").clicked() {
                result = Some(ExportWindowResult::Export(self.request()));
            }
            if ui.button("Cancel").clicked() {
                self.confirm_replace = false;
            }
        });
        result
    }

    fn request(&self) -> ExportRequest {
        ExportRequest {
            spec: self.spec.clone(),
            details: self.details.clone(),
            include_details: self.include_details,
            dest: self.dest(),
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui, image: (u32, u32, u8)) -> Option<ExportWindowResult> {
        let mut changed_format = false;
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
                    let mut choices = vec![
                        OutputProfile::Source,
                        OutputProfile::Srgb,
                        OutputProfile::AdobeRgb,
                        OutputProfile::ProPhoto,
                        OutputProfile::DisplayP3,
                    ];
                    if image.2 == 1 {
                        choices.push(OutputProfile::GrayGamma22);
                    }
                    ComboBox::from_id_salt("export_profile")
                        .selected_text(profile_label(&self.spec.profile))
                        .show_ui(ui, |ui| {
                            for c in choices {
                                let label = profile_label(&c);
                                ui.selectable_value(&mut self.spec.profile, c, label);
                            }
                        });
                }
                ui.end_row();

                ui.label("");
                match resolve_export(&self.spec, image.0, image.1, image.2) {
                    Ok(r) => {
                        ui.label(RichText::new(format!("{} × {} pixels", r.width, r.height)).weak())
                    }
                    Err(err) => ui.colored_label(ui.visuals().warn_fg_color, err.to_string()),
                };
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

        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_preset_name)
                    .hint_text("Preset name")
                    .desired_width(160.0),
            );
            if ui.button("Save as preset").clicked() {
                let preset = ExportPreset {
                    name: self.new_preset_name.trim().to_string(),
                    spec: self.spec.clone(),
                    suffix: self.suffix.clone(),
                    builtin: false,
                };
                match save_preset(&self.presets_dir, &preset) {
                    Ok(()) => {
                        self.presets = load_presets(&self.presets_dir);
                        if let Some(i) = self.presets.iter().position(|p| p.name == preset.name) {
                            self.chosen = i;
                        }
                        self.message =
                            Some(format!("Saved the preset \u{201c}{}\u{201d}.", preset.name));
                        self.new_preset_name.clear();
                    }
                    Err(err) => self.message = Some(format!("Couldn't save the preset: {err}.")),
                }
            }
        });
        if let Some(message) = &self.message {
            ui.label(RichText::new(message).weak());
        }

        ui.separator();
        let mut result = None;
        ui.horizontal(|ui| {
            let ok = resolve_export(&self.spec, image.0, image.1, image.2).is_ok()
                && !self.file_name.trim().is_empty();
            if ui.add_enabled(ok, egui::Button::new("Export")).clicked() {
                result = self.export_clicked();
            }
            if ui.button("Cancel").clicked() {
                result = Some(ExportWindowResult::Close);
            }
        });
        result
    }

    /// Export pressed: refuses the scan itself, makes the folder, and asks
    /// before replacing a file.
    fn export_clicked(&mut self) -> Option<ExportWindowResult> {
        let dest = self.dest();
        if is_the_scan(&dest, &self.scan) {
            self.message = Some(
                "That would overwrite your original scan. Choose a different name or folder."
                    .into(),
            );
            return None;
        }
        if let Err(err) = std::fs::create_dir_all(&self.folder) {
            self.message = Some(format!("Couldn't make the folder: {err}."));
            return None;
        }
        if dest.exists() {
            self.confirm_replace = true;
            return None;
        }
        Some(ExportWindowResult::Export(self.request()))
    }
}

/// Whether `dest` names the scan, as far as the paths show. The export
/// itself checks by file identity as well.
fn is_the_scan(dest: &Path, scan: &Path) -> bool {
    let canonical = |p: &Path| std::fs::canonicalize(p).ok();
    dest == scan || (canonical(dest).is_some() && canonical(dest) == canonical(scan))
}
