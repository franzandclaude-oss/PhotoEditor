//! PhotoEditor desktop application.

use eframe::egui;
use pe_app::app::PhotoEditorApp;
use pe_app::debug::parse_args;

const APP_NAME: &str = "PhotoEditor";

fn main() -> eframe::Result {
    // A scan to open (as "Open with" passes it), and `--debug` for the
    // readout of frame rate, open-to-sharp time and tile counts.
    let args = parse_args(std::env::args_os().skip(1));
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
            if args.debug {
                app.show_debug();
            }
            // A scan named when starting (as "Open with" does) is opened.
            if let Some(path) = args.path {
                app.open(path);
            }
            Ok(Box::new(app))
        }),
    )
}
