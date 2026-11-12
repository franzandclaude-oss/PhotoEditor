//! PhotoEditor desktop application.

use eframe::egui;

const APP_NAME: &str = "PhotoEditor";

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        // The app dithers its own 8-bit output, so the framework must not add more.
        dithering: false,
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|_cc| Ok(Box::new(PhotoEditorApp))),
    )
}

#[derive(Debug)]
struct PhotoEditorApp;

impl eframe::App for PhotoEditorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.centered_and_justified(|ui| {
                ui.label("No photo open");
            });
        });
    }
}
