//! The histogram at the top of the right-hand panel (plan, Task 11): red,
//! green and blue overlaid (or one grey) with the luminance over them, from
//! the histogram the session keeps for the open photo
//! (`PhotoView::shown_histogram`): at full strength while it is of the
//! document on screen, dimmed (the last one for this photo and version)
//! until the new one comes.

use crate::panels::tool_panel::IMAGE_TOOLS_BUILT;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use pe_engine::Histogram;

/// How tall the histogram is, in points.
pub const HEIGHT: f32 = 80.0;

/// What the histogram is drawn from.
pub struct HistogramView<'a> {
    /// The histogram to draw, if there is one.
    pub histogram: Option<&'a Histogram>,
    /// It is of the document on screen: full strength. Otherwise it is the
    /// last one for this photo and version, drawn dimmed until the new one
    /// comes.
    pub current: bool,
    /// A grey scan: one grey set of bins.
    pub gray: bool,
    /// The clipping overlay is switched on with this button (the button is
    /// drawn pressed in).
    pub clipping: bool,
}

/// What the user did in the histogram.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistogramChange {
    ShowClipping(bool),
}

/// Heights 0..=1 for the bars of one set of bins. The tallest of the
/// bins from 1 to 254 is the full height: a spike at black or white (the
/// clipped pixels) is cut off at the top rather than flattening the rest.
/// No pixels counted: all zero.
pub fn bar_heights(bins: &[u32; 256]) -> [f32; 256] {
    let tallest = bins[1..255].iter().copied().max().unwrap_or(0);
    let mut heights = [0.0; 256];
    if tallest == 0 {
        // Nothing between the ends: the ends alone, in proportion.
        let ends = bins[0].max(bins[255]);
        if ends > 0 {
            for (height, &count) in heights.iter_mut().zip(bins) {
                *height = count as f32 / ends as f32;
            }
        }
        return heights;
    }
    for (height, &count) in heights.iter_mut().zip(bins) {
        *height = (count as f32 / tallest as f32).min(1.0);
    }
    heights
}

/// Draws one set of bins as bars filling `rect` from the bottom.
pub fn draw_bins(painter: &egui::Painter, rect: Rect, bins: &[u32; 256], fill: Color32) {
    let heights = bar_heights(bins);
    let bar = rect.width() / 256.0;
    // One mesh, each bar ending exactly where the next begins: no seams
    // and no doubled colour where translucent bars would overlap.
    let mut mesh = egui::Mesh::default();
    for (i, height) in heights.iter().enumerate() {
        if *height <= 0.0 {
            continue;
        }
        let bar_rect = Rect::from_min_max(
            Pos2::new(
                rect.left() + i as f32 * bar,
                rect.bottom() - height * rect.height(),
            ),
            Pos2::new(rect.left() + (i + 1) as f32 * bar, rect.bottom()),
        );
        mesh.add_colored_rect(bar_rect, fill);
    }
    painter.add(Shape::mesh(mesh));
}

/// The luminance as a line over the bars.
fn draw_line(painter: &egui::Painter, rect: Rect, bins: &[u32; 256], stroke: Stroke) {
    let heights = bar_heights(bins);
    let points: Vec<Pos2> = heights
        .iter()
        .enumerate()
        .map(|(i, height)| {
            Pos2::new(
                rect.left() + (i as f32 + 0.5) / 256.0 * rect.width(),
                rect.bottom() - height * rect.height(),
            )
        })
        .collect();
    painter.add(Shape::line(points, stroke));
}

const RED: Color32 = Color32::from_rgba_premultiplied(120, 28, 28, 120);
const GREEN: Color32 = Color32::from_rgba_premultiplied(24, 100, 24, 120);
const BLUE: Color32 = Color32::from_rgba_premultiplied(30, 50, 130, 120);
const GREY: Color32 = Color32::from_rgba_premultiplied(140, 140, 140, 190);
const LUMA: Color32 = Color32::from_gray(225);

/// How strongly a histogram is drawn: full while it is of the document on
/// screen, dimmed while it is the last one, kept until the new one comes.
pub const STALE_STRENGTH: f32 = 0.35;

pub fn strength(current: bool) -> f32 {
    match current {
        true => 1.0,
        false => STALE_STRENGTH,
    }
}

/// Draws the histogram, as wide as the panel. While none is current, an
/// empty box of the same size (nothing jumps when it comes).
pub fn histogram_ui(ui: &mut egui::Ui, view: &HistogramView) -> Option<HistogramChange> {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, Color32::from_gray(24));
    if let Some(histogram) = view.histogram {
        let strength = strength(view.current);
        match view.gray {
            true => draw_bins(
                &painter,
                rect,
                &histogram.luma,
                GREY.gamma_multiply(strength),
            ),
            false => {
                draw_bins(&painter, rect, &histogram.red, RED.gamma_multiply(strength));
                draw_bins(
                    &painter,
                    rect,
                    &histogram.green,
                    GREEN.gamma_multiply(strength),
                );
                draw_bins(
                    &painter,
                    rect,
                    &histogram.blue,
                    BLUE.gamma_multiply(strength),
                );
                let line = Stroke::new(1.0, LUMA.gamma_multiply(strength));
                draw_line(&painter, rect, &histogram.luma, line);
            }
        }
    }
    // The corner button for the clipping overlay: one toggle for both ends
    // (decision 90).
    let mut change = None;
    let corner = Rect::from_min_size(
        rect.right_top() + Vec2::new(-34.0, 3.0),
        Vec2::new(31.0, 18.0),
    );
    // Placed without moving the cursor (a child ui, not `put`, which would
    // pull the layout up).
    let mut corner_ui = ui.new_child(egui::UiBuilder::new().max_rect(corner).layout(
        egui::Layout::centered_and_justified(egui::Direction::TopDown),
    ));
    let button = corner_ui.add_enabled(
        IMAGE_TOOLS_BUILT,
        egui::Button::new(egui::RichText::new("Clip").small()).selected(view.clipping),
    );
    let button = button.on_hover_text("Show clipped shadows (blue) and highlights (red)");
    if button.clicked() {
        change = Some(HistogramChange::ShowClipping(!view.clipping));
    }
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The strongest alpha among the bars drawn for a histogram, current
    /// or stale: one frame, headless.
    fn bar_alpha(current: bool, gray: bool) -> u8 {
        fn meshes(shape: &Shape, alpha: &mut u8) {
            match shape {
                Shape::Mesh(mesh) => {
                    for vertex in &mesh.vertices {
                        *alpha = (*alpha).max(vertex.color.a());
                    }
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| meshes(shape, alpha)),
                _ => {}
            }
        }
        let mut histogram = Histogram::empty();
        histogram.red[100] = 10;
        histogram.green[100] = 10;
        histogram.blue[100] = 10;
        histogram.luma[100] = 10;
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            histogram_ui(
                ui,
                &HistogramView {
                    histogram: Some(&histogram),
                    current,
                    gray,
                    clipping: false,
                },
            );
        });
        let mut alpha = 0;
        for clipped in &output.shapes {
            meshes(&clipped.shape, &mut alpha);
        }
        output.drop_without_applying_deltas();
        alpha
    }

    #[test]
    fn a_stale_histogram_is_drawn_fainter_than_a_current_one() {
        for gray in [false, true] {
            let (now, stale) = (bar_alpha(true, gray), bar_alpha(false, gray));
            assert!(now > 0, "the bars are drawn (gray {gray})");
            assert!(stale > 0, "a stale one still is (gray {gray})");
            assert!(stale < now, "gray {gray}: stale {stale}, current {now}");
        }
    }

    fn bins(values: &[(usize, u32)]) -> [u32; 256] {
        let mut bins = [0; 256];
        for &(i, n) in values {
            bins[i] = n;
        }
        bins
    }

    #[test]
    fn the_tallest_bar_between_the_ends_is_full_height() {
        let h = bar_heights(&bins(&[(50, 200), (51, 100), (120, 50)]));
        assert_eq!(h[50], 1.0);
        assert_eq!(h[51], 0.5);
        assert_eq!(h[120], 0.25);
        assert_eq!(h[0], 0.0);
    }

    #[test]
    fn a_spike_at_an_end_is_cut_off_not_the_scale() {
        let h = bar_heights(&bins(&[(0, 9_000), (255, 4_000), (100, 10), (101, 5)]));
        assert_eq!(h[0], 1.0, "cut off at the top");
        assert_eq!(h[255], 1.0);
        assert_eq!(h[100], 1.0, "the rest still shows");
        assert_eq!(h[101], 0.5);
    }

    #[test]
    fn nothing_but_the_ends_is_drawn_in_proportion() {
        let h = bar_heights(&bins(&[(0, 200), (255, 100)]));
        assert_eq!((h[0], h[255]), (1.0, 0.5));
    }

    #[test]
    fn no_pixels_is_all_zero() {
        assert!(bar_heights(&[0; 256]).iter().all(|h| *h == 0.0));
    }
}
