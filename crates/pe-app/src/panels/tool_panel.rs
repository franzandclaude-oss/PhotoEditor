//! The frame every tool panel uses (plan, Task 11): a header with the
//! panel's name, an on/off switch and a reset button, and a body that
//! folds away.

use eframe::egui::{self, Ui};

/// Whether the eyedroppers, the clipping overlay and what goes with it
/// are built. They are since Task 12; while they weren't, their buttons
/// were drawn but disabled, so nothing on screen promised what did not
/// work yet. (The switch stays, for a button that is drawn before its tool
/// is built.)
pub const IMAGE_TOOLS_BUILT: bool = true;

/// A tool panel's own state, kept by the window between frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolPanel {
    pub title: &'static str,
    /// Whether the body is shown.
    pub open: bool,
}

/// What the header was used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelChange {
    /// The on/off switch: the tool's own, which also gives before/after
    /// for that one tool (Task 17).
    On(bool),
    /// Back to the tool's defaults.
    Reset,
}

/// Draws the panel: the header, and the body while it is open. `on` is
/// whether the tool is switched on; the body is greyed and not usable
/// while it is off. Returns what the header was used for, and what the
/// body returned (none while it is folded away).
pub fn tool_panel<R>(
    ui: &mut Ui,
    panel: &mut ToolPanel,
    on: bool,
    body: impl FnOnce(&mut Ui) -> R,
) -> (Option<PanelChange>, Option<R>) {
    tool_panel_with(ui, panel, on, None, body)
}

/// As [`tool_panel`], for a tool that may be unavailable: with a message
/// in `unavailable`, the switch, Reset and body are greyed and the message
/// sits under the header line (folded or not). The title still folds.
pub fn tool_panel_with<R>(
    ui: &mut Ui,
    panel: &mut ToolPanel,
    on: bool,
    unavailable: Option<&str>,
    body: impl FnOnce(&mut Ui) -> R,
) -> (Option<PanelChange>, Option<R>) {
    let usable = unavailable.is_none();
    let mut change = None;
    ui.horizontal(|ui| {
        let arrow = match panel.open {
            true => "▾",
            false => "▸",
        };
        let title = egui::RichText::new(format!("{arrow} {}", panel.title)).strong();
        if ui
            .add(egui::Label::new(title).sense(egui::Sense::click()))
            .clicked()
        {
            panel.open = !panel.open;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !usable {
                ui.disable();
            }
            if ui
                .small_button("Reset")
                .on_hover_text("Put this tool back to its defaults")
                .clicked()
            {
                change = Some(PanelChange::Reset);
            }
            let mut switched = on;
            if ui
                .checkbox(&mut switched, "")
                .on_hover_text("Switch this tool on or off")
                .changed()
            {
                change = Some(PanelChange::On(switched));
            }
        });
    });
    if let Some(message) = unavailable {
        ui.weak(message);
    }
    let shown = match panel.open {
        true => Some(ui.add_enabled_ui(on && usable, body).inner),
        false => None,
    };
    (change, shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs one frame of `show` in a window of its own, without a screen.
    fn frame(show: impl FnOnce(&mut Ui)) {
        let ctx = egui::Context::default();
        let mut show = Some(show);
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            if let Some(show) = show.take() {
                show(ui);
            }
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn a_folded_panel_does_not_draw_its_body() {
        frame(|ui| {
            let mut panel = ToolPanel {
                title: "Levels",
                open: false,
            };
            let mut drawn = false;
            let (change, shown) = tool_panel(ui, &mut panel, true, |_| drawn = true);
            assert!(!drawn);
            assert_eq!((change, shown), (None, None));
        });
    }

    #[test]
    fn an_open_panel_returns_what_its_body_returns() {
        frame(|ui| {
            let mut panel = ToolPanel {
                title: "Levels",
                open: true,
            };
            let (change, shown) = tool_panel(ui, &mut panel, true, |_| 42);
            assert_eq!((change, shown), (None, Some(42)));
            // Switched off, the body is still drawn (greyed).
            let (_, shown) = tool_panel(ui, &mut panel, false, |_| 7);
            assert_eq!(shown, Some(7));
        });
    }
}
