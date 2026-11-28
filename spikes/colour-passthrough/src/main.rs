//! Task 1b: do 8-bit values put in an egui texture reach the screen
//! unchanged? Shows known patches, one texel per physical pixel, and logs
//! the surface format and where the patches are on screen.

use eframe::egui;

const PATCH: usize = 40;

/// Every patch: its value and its place in the texture (x, y in texels).
fn patches() -> Vec<([u8; 3], usize, usize)> {
    let mut out = Vec::new();
    let mut greys: Vec<u8> = (0..16).map(|i| (i * 16) as u8).collect();
    greys.push(255);
    for (i, g) in greys.iter().enumerate() {
        out.push(([*g; 3], i * PATCH, 0));
    }
    for (row, level) in [64u8, 128, 255].iter().enumerate() {
        for (c, rgb) in [[*level, 0, 0], [0, *level, 0], [0, 0, *level]]
            .iter()
            .enumerate()
        {
            out.push((*rgb, c * PATCH, PATCH * (1 + row)));
        }
    }
    out
}

const W: usize = 17 * PATCH;
const RAMP_Y: usize = 4 * PATCH;
const H: usize = RAMP_Y + PATCH;

fn image() -> egui::ColorImage {
    let mut px = vec![egui::Color32::from_rgb(90, 30, 120); W * H];
    for (rgb, x0, y0) in patches() {
        for y in y0..y0 + PATCH {
            for x in x0..x0 + PATCH {
                px[y * W + x] = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            }
        }
    }
    // A 0–255 ramp, two texels per step.
    for y in RAMP_Y..H {
        for x in 0..512 {
            let v = (x / 2) as u8;
            px[y * W + x] = egui::Color32::from_rgb(v, v, v);
        }
    }
    egui::ColorImage::new([W, H], px)
}

struct Spike {
    texture: egui::TextureHandle,
    logged: bool,
}

impl eframe::App for Spike {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_rgb(90, 30, 120)))
            .show(ui, |ui| {
                let ppp = ui.ctx().pixels_per_point();
                let size = egui::vec2(W as f32 / ppp, H as f32 / ppp);
                // Whole physical pixels from the window's corner.
                let at = egui::pos2(8.0, 8.0);
                let rect = egui::Rect::from_min_size(at, size);
                ui.painter().image(
                    self.texture.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                if !self.logged {
                    let inner = ui.ctx().input(|i| i.viewport().inner_rect);
                    if let Some(inner) = inner {
                        println!(
                            "LAYOUT ppp={ppp} inner_min=({},{}) image_at=({},{}) texels={W}x{H} patch={PATCH}",
                            inner.min.x, inner.min.y, at.x, at.y
                        );
                        self.logged = true;
                    }
                }
            });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        dithering: false,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([W as f32 / 2.0 + 40.0, H as f32 / 2.0 + 40.0])
            .with_position([120.0, 160.0])
            .with_title("Colour pass-through"),
        ..Default::default()
    };
    eframe::run_native(
        "Colour pass-through",
        options,
        Box::new(|cc| {
            if let Some(rs) = &cc.wgpu_render_state {
                println!("SURFACE target_format={:?}", rs.target_format);
                println!("ADAPTER {:?}", rs.adapter.get_info());
            }
            let texture = cc.egui_ctx.load_texture(
                "patches",
                image(),
                egui::TextureOptions::NEAREST,
            );
            Ok(Box::new(Spike {
                texture,
                logged: false,
            }))
        }),
    )
}
