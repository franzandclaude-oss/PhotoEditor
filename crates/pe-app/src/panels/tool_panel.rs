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

/// How many points of a panel may be cut off and it still count as on
/// show. A shortcut's scroll leaves the title 3 points below the top
/// (the column's item spacing); 8 allows for that with room to spare.
const SEEN_SLACK: f32 = 8.0;

/// Where the last frame's note of a panel's title being in view is kept.
fn seen_id(title: &str) -> egui::Id {
    egui::Id::unique(("tool_panel_on_show", title))
}

/// Whether the panel called `title` was on show when it was last drawn:
/// its title inside the visible part of its scroll area, and as much of
/// the panel showing as the column can hold (all of it, or, for a panel
/// taller than the column, the column filled from its title down). False
/// for a panel that was not drawn in the frame before this one (a note
/// left from earlier, before a different photo was opened, is not
/// trusted).
pub fn on_show(ctx: &egui::Context, title: &str) -> bool {
    let now = ctx.cumulative_frame_nr();
    match ctx.data(|data| data.get_temp::<(u64, bool)>(seen_id(title))) {
        Some((drawn, seen)) => seen && drawn + 1 == now,
        None => false,
    }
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
    let mut title_rect = egui::Rect::NOTHING;
    let header = ui.horizontal(|ui| {
        let arrow = match panel.open {
            true => "▾",
            false => "▸",
        };
        // A button with no frame until the pointer is over it: then it is
        // lit and the pointer is a hand, so the title looks clickable
        // (Ste's idea from the Task 14 hand check).
        let title = egui::RichText::new(format!("{arrow} {}", panel.title)).strong();
        let title = ui
            .add(egui::Button::new(title).frame_when_inactive(false))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        title_rect = title.rect;
        if title.clicked() {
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
    let mut whole = header.response.rect;
    let shown = match panel.open {
        true => {
            let body = ui.add_enabled_ui(on && usable, body);
            whole = whole.union(body.response.rect);
            Some(body.inner)
        }
        false => None,
    };
    // Kept for the panel's shortcut (see `on_show`). Inside a scroll
    // area the ui's clip rectangle is the part of the column on show.
    let clip = ui.clip_rect();
    let showing = clip.intersect(whole).height();
    let seen =
        clip.contains_rect(title_rect) && showing + SEEN_SLACK >= whole.height().min(clip.height());
    let drawn = ui.ctx().cumulative_frame_nr();
    ui.ctx()
        .data_mut(|data| data.insert_temp(seen_id(panel.title), (drawn, seen)));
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

    /// What one frame of a Levels panel, with the pointer at `pointer` (or
    /// nowhere), asks of the screen: the pointer's shape, whether a filled
    /// (visible) box is drawn under `look` and where the panel began.
    fn panel_frame(
        ctx: &egui::Context,
        pointer: Option<egui::Pos2>,
        look: egui::Pos2,
    ) -> (egui::CursorIcon, bool, egui::Pos2) {
        fn filled_under(shape: &egui::Shape, at: egui::Pos2) -> bool {
            match shape {
                egui::Shape::Rect(r) => r.fill.a() > 0 && r.rect.contains(at),
                egui::Shape::Vec(all) => all.iter().any(|s| filled_under(s, at)),
                _ => false,
            }
        }
        let mut input = egui::RawInput::default();
        if let Some(at) = pointer {
            input.events.push(egui::Event::PointerMoved(at));
        }
        let mut start = egui::Pos2::ZERO;
        let output = ctx.run_ui(input, |ui| {
            start = ui.cursor().min;
            let mut panel = ToolPanel {
                title: "Levels",
                open: false,
            };
            tool_panel(ui, &mut panel, true, |_| ());
        });
        let lit = output.shapes.iter().any(|c| filled_under(&c.shape, look));
        let icon = output.platform_output.cursor_icon;
        output.drop_without_applying_deltas();
        (icon, lit, start)
    }

    /// Ste's idea from the Task 14 hand check: a panel's title folds it,
    /// so it looks clickable when the pointer is over it.
    #[test]
    fn a_title_under_the_pointer_shows_a_hand_and_a_highlight() {
        let ctx = egui::Context::default();
        let (_, _, start) = panel_frame(&ctx, None, egui::Pos2::ZERO);
        let over = start + egui::vec2(12.0, 6.0);
        let (_, lit, _) = panel_frame(&ctx, None, over);
        assert!(!lit, "the title is lit with no pointer over it");
        // The pointer moves there, then a frame is drawn with it there.
        panel_frame(&ctx, Some(over), over);
        let (icon, lit, _) = panel_frame(&ctx, Some(over), over);
        assert_eq!(icon, egui::CursorIcon::PointingHand);
        assert!(lit, "the title is not lit under the pointer");
        // Away from the title, neither.
        let away = start + egui::vec2(12.0, 200.0);
        panel_frame(&ctx, Some(away), over);
        let (icon, lit, _) = panel_frame(&ctx, Some(away), over);
        assert_eq!(icon, egui::CursorIcon::Default);
        assert!(!lit, "the title stays lit after the pointer has gone");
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
