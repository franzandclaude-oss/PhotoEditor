//! PhotoEditor desktop application.

use eframe::egui;
use pe_app::app::PhotoEditorApp;

const APP_NAME: &str = "PhotoEditor";

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        // The app dithers its own 8-bit output, so the framework must not add more.
        dithering: false,
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([640.0, 420.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            let mut app = PhotoEditorApp::new(cc);
            // A scan named when starting (as "Open with" does) is opened.
            if let Some(path) = std::env::args_os().nth(1) {
                app.open(path.into());
            }
            Ok(Box::new(app))
        }),
    )
}
