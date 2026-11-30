//! The top bar (plan, Task 19): always one row, however long the file
//! name is and however many notices there are.
//!
//! The buttons stay on the left, and what comes and goes (progress,
//! versions, notices, "Saving…", Export… and its news) sits against the
//! right edge. What is left between them goes to the file name, which
//! shortens with an ellipsis. If the window is too narrow even for the
//! buttons, the left side is cut off where the right side begins, so
//! *Export…* and the notices stay in reach; the bar never wraps.

use super::*;

/// The room the file name must have to be worth showing: an ellipsis and
/// a letter or two.
pub(super) const MIN_NAME_ROOM: f32 = 24.0;

/// The width of the versions drop-down: a longer name is cut short with
/// an ellipsis (it is in full on hover).
const VERSION_WIDTH: f32 = 120.0;

/// The widest the list of notices may be in its pop-up.
const NOTICES_WIDTH: f32 = 380.0;

/// How the bar's width is shared: `bar` points wide, with the right
/// side `right` wide and `gap` between the sides. Returns the width the
/// left side may use, and where the right side starts (counted from the
/// bar's left edge). The left side is never given a negative width, and
/// the right side keeps its place at the right edge whatever the left
/// side holds. If the right side is wider than the bar it starts at the
/// left edge (so its first item can be reached) and runs off the right.
pub(super) fn share_bar(bar: f32, right: f32, gap: f32) -> (f32, f32) {
    ((bar - right - gap).max(0.0), (bar - right).max(0.0))
}

/// What the file name gets, when the left side has `left` points to its
/// width and the buttons before the name have used `used` of them
/// (`gap` is the space after them): the rest, or nothing when that is too
/// little to show an ellipsis in.
pub(super) fn name_room(left: f32, used: f32, gap: f32) -> Option<f32> {
    let room = left - used - gap;
    (room >= MIN_NAME_ROOM).then_some(room)
}

/// The words on the notices badge.
pub(super) fn notices_label(count: usize) -> String {
    match count {
        1 => "\u{26a0} 1 notice".to_string(),
        n => format!("\u{26a0} {n} notices"),
    }
}

/// Where the last frame's width of the bar's right side is kept.
fn right_width_id() -> egui::Id {
    egui::Id::unique("top_bar_right_width")
}

/// Where the bar's height is kept, for the tests.
#[cfg(test)]
pub(super) fn height_id() -> egui::Id {
    egui::Id::unique("top_bar_height")
}

/// Where the number of notices is kept, for the tests.
#[cfg(test)]
pub(super) fn notices_id() -> egui::Id {
    egui::Id::unique("top_bar_notices")
}

/// Where the words of the notices are kept, for the tests.
#[cfg(test)]
pub(super) fn notice_texts_id() -> egui::Id {
    egui::Id::unique("top_bar_notice_texts")
}

/// Where the rectangles the tests look at are kept: the right side's, and
/// the notices badge's.
#[cfg(test)]
pub(super) fn rect_id(which: &'static str) -> egui::Id {
    egui::Id::unique(("top_bar_rect", which))
}

/// One piece of export news that is only information (done, failed, not
/// made): a small button with a few words, the whole text and its own
/// buttons in a pop-up on a click. Returns the index of the pop-up's
/// button that was pressed, if any. A warning `colour` is for bad news.
pub(super) fn info_item(
    ui: &mut egui::Ui,
    words: &str,
    colour: Option<egui::Color32>,
    text: &str,
    buttons: &[&str],
) -> Option<usize> {
    let mut rich = RichText::new(format!("{words} \u{25be}"));
    if let Some(colour) = colour {
        rich = rich.color(colour);
    }
    let response = ui.small_button(rich).on_hover_text(text);
    let mut pressed = None;
    egui::Popup::from_toggle_button_response(&response)
        .width(NOTICES_WIDTH)
        .show(|ui| {
            ui.set_max_width(NOTICES_WIDTH);
            ui.add(egui::Label::new(text).wrap());
            if !buttons.is_empty() {
                ui.horizontal(|ui| {
                    for (i, label) in buttons.iter().enumerate() {
                        if ui.button(*label).clicked() {
                            pressed = Some(i);
                        }
                    }
                });
            }
        });
    pressed
}

/// The badge that says how many notices there are; hovering lists them,
/// and a click opens the list in a pop-up (where the words wrap).
fn notices_badge(ui: &mut egui::Ui, notices: &[String]) {
    let colour = ui.visuals().warn_fg_color;
    let response = egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, colour))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(notices_label(notices.len())).color(colour))
                    .sense(egui::Sense::click()),
            )
        })
        .inner
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(notices.join("\n"));
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(rect_id("badge"), response.rect));
    egui::Popup::from_toggle_button_response(&response)
        .width(NOTICES_WIDTH)
        .show(|ui| {
            ui.set_max_width(NOTICES_WIDTH);
            for (i, text) in notices.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                ui.add(egui::Label::new(text).wrap());
            }
        });
}

impl PhotoEditorApp {
    /// The toolbar. Returns what was pressed.
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui, effects: &mut Vec<Effect>) -> Vec<Command> {
        let mut pressed = Vec::new();
        let view = self.session.view();
        let loading = view
            .loading
            .map(|(path, fraction)| (path.to_path_buf(), fraction));
        let photo_name = view.photo.as_ref().map(|p| {
            p.state
                .scan_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let saving = view.queue.busy;
        let editable = view.photo.as_ref().is_some_and(|p| !p.frozen);
        let can_undo = editable && view.photo.as_ref().is_some_and(|p| p.state.can_undo());
        let can_redo = editable && view.photo.as_ref().is_some_and(|p| p.state.can_redo());
        let (versions, current): (Vec<String>, usize) = view
            .photo
            .as_ref()
            .map(|p| {
                let names = p.state.version_names().into_iter().map(String::from);
                (names.collect(), p.state.current_version())
            })
            .unwrap_or_default();
        let mut notices: Vec<String> = view
            .photo
            .as_ref()
            .map(|p| {
                let mut badges = photo_badges(p.notice, &p.state.doc().film);
                badges.extend(p.badges.iter().cloned());
                badges
            })
            .unwrap_or_default();
        notices.extend(drawing_badges(
            self.display.fell_back(),
            &self.viewer.tile_failures(),
            self.viewer.generation(),
            view.photo.is_some(),
        ));
        drop(view);
        let screen = self.display.profile().description().to_string();
        let mut cancel = false;
        let panel = egui::Panel::top("toolbar").show(ui, |ui| {
            let row = ui.spacing().interact_size.y;
            let gap = ui.spacing().item_spacing.x;
            // The row has its height from here, whatever it holds.
            let (bar, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), row), egui::Sense::hover());
            let last_right: f32 = ui
                .ctx()
                .data(|d| d.get_temp(right_width_id()))
                .unwrap_or(0.0);
            let (left_width, right_at) = share_bar(bar.width(), last_right, gap);
            let side = |ui: &mut egui::Ui, rect: egui::Rect, salt: &str| {
                ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(salt)
                        .max_rect(rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                )
            };

            // The left side: the buttons, then the name in what is left.
            let left_rect = egui::Rect::from_min_size(bar.min, egui::vec2(left_width, row));
            let mut left = side(ui, left_rect, "bar_left");
            // What doesn't fit is cut off here, not drawn over the right
            // side (nor can it be pressed there).
            left.set_clip_rect(left_rect.intersect(ui.clip_rect()));
            #[cfg(test)]
            let buttons_end: f32;
            {
                let ui = &mut left;
                if ui.button("Open…").clicked() {
                    pressed.push(Command::Open);
                }
                ui.separator();
                let has_photo = photo_name.is_some();
                if ui
                    .add_enabled(has_photo, egui::Button::new("Fit"))
                    .clicked()
                {
                    pressed.push(Command::Fit);
                }
                if ui
                    .add_enabled(has_photo, egui::Button::new("100%"))
                    .clicked()
                {
                    pressed.push(Command::ActualPixels);
                }
                if ui.add_enabled(has_photo, egui::Button::new("−")).clicked() {
                    pressed.push(Command::ZoomOut);
                }
                if ui.add_enabled(has_photo, egui::Button::new("+")).clicked() {
                    pressed.push(Command::ZoomIn);
                }
                // The before-and-after split view (Task 17).
                if ui
                    .add_enabled(
                        has_photo,
                        egui::Button::new("Before | After").selected(self.viewer.split()),
                    )
                    .on_hover_text("Split the view: before on the left, after on the right (Shift+\\). Hold \\ to see the whole picture as it was before.")
                    .clicked()
                {
                    pressed.push(Command::ToggleSplit);
                }
                ui.separator();
                let button = |ui: &mut egui::Ui, enabled: bool, text: &str, tip: &str| {
                    ui.add_enabled(enabled, egui::Button::new(text))
                        .on_hover_text(tip)
                        .clicked()
                };
                if button(
                    ui,
                    editable,
                    "Turn left",
                    "A quarter turn anticlockwise (Ctrl/Cmd+[)",
                ) {
                    pressed.push(Command::RotateCcw);
                }
                if button(
                    ui,
                    editable,
                    "Turn right",
                    "A quarter turn clockwise (Ctrl/Cmd+])",
                ) {
                    pressed.push(Command::RotateCw);
                }
                if button(ui, can_undo, "Undo", "Ctrl/Cmd+Z") {
                    pressed.push(Command::Undo);
                }
                if button(ui, can_redo, "Redo", "Ctrl/Cmd+Shift+Z") {
                    pressed.push(Command::Redo);
                }
                ui.separator();
                if let (Some(zoom), true) = (self.viewer.zoom(), has_photo) {
                    // Physical pixels per photo pixel: 100% is one to one.
                    ui.label(format!("{:.0}%", zoom * 100.0))
                        .on_hover_text(format!("Screen colour profile: {screen}"));
                }
                // The zoom figure is the last of the buttons' side.
                #[cfg(test)]
                {
                    buttons_end = ui.min_rect().right();
                }
                ui.separator();
                // The name, in what is left: shortened with an ellipsis,
                // and in full on hover.
                let words = match (&loading, &photo_name) {
                    (Some((path, _)), _) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy())
                            .unwrap_or_default();
                        Some(format!("Opening {name}"))
                    }
                    (None, name) => name.clone(),
                };
                let used = ui.cursor().left() - left_rect.left();
                if let (Some(words), Some(room)) = (words, name_room(left_width, used, gap)) {
                    ui.allocate_ui_with_layout(
                        egui::vec2(room, row),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(&words).truncate())
                                .on_hover_text(&words);
                        },
                    );
                }
            }

            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(rect_id("left"), left.min_rect());
                d.insert_temp(rect_id("left_room"), left_rect);
                d.insert_temp(rect_id("buttons_end"), buttons_end);
            });
            // The right side, from where it began last frame, so that its
            // end is the bar's.
            let right_rect = egui::Rect::from_min_max(
                egui::pos2(bar.left() + right_at, bar.top()),
                egui::pos2(bar.left() + right_at + 4000.0, bar.bottom()),
            );
            let mut right = side(ui, right_rect, "bar_right");
            {
                let ui = &mut right;
                // The right side is tight on room, so its items sit a
                // little closer than the left's.
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some((_, fraction)) = &loading {
                    ui.add(
                        egui::ProgressBar::new(*fraction)
                            .desired_width(100.0)
                            .show_percentage(),
                    );
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                }
                if !versions.is_empty() {
                    self.versions_bar(ui, &versions, current, editable, effects);
                }
                if !notices.is_empty() {
                    notices_badge(ui, &notices);
                }
                // Its room is always kept, shown or not: if the words came
                // and went, the right side would change its width for the
                // length of each save, and the name would flicker.
                ui.add_visible(saving, egui::Label::new(RichText::new("Saving…").weak()));
                ui.separator();
                let may_export = self.session.may_export();
                let tip = may_export
                    .as_ref()
                    .err()
                    .cloned()
                    .unwrap_or_else(|| "Ctrl/Cmd+E".into());
                if ui
                    .add_enabled(may_export.is_ok(), egui::Button::new("Export…"))
                    .on_hover_text(tip)
                    .on_disabled_hover_text(may_export.err().unwrap_or_default())
                    .clicked()
                {
                    pressed.push(Command::Export);
                }
                self.export_status(ui, effects);
            }
            // Next frame it starts here. A change in width is laid out
            // again before this frame is shown, so it is never out of
            // place on screen.
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(rect_id("right"), right.min_rect()));
            let right_now = right.min_rect().width();
            if (right_now - last_right).abs() > 0.5 {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(right_width_id(), right_now));
                ui.ctx().request_discard("top bar width");
                // egui turns down a discard after its second pass; the
                // repaint then puts it right on the next frame.
                ui.ctx().request_repaint();
            }
        });
        #[cfg(test)]
        {
            let height = panel.response.rect.height();
            ui.ctx().data_mut(|d| {
                d.insert_temp(height_id(), height);
                d.insert_temp(notices_id(), notices.len());
                d.insert_temp(notice_texts_id(), notices.clone());
            });
        }
        #[cfg(not(test))]
        let _ = panel;
        if cancel {
            self.act(Action::CancelLoad, effects);
        }
        pressed
    }

    /// The versions of the photo: which one is shown, in a drop-down that
    /// also holds New version…, Rename… and Delete…, so the group is one
    /// small item however many versions there are. Each version keeps its
    /// own undo history.
    fn versions_bar(
        &mut self,
        ui: &mut egui::Ui,
        names: &[String],
        current: usize,
        editable: bool,
        effects: &mut Vec<Effect>,
    ) {
        let mut switch = None;
        let mut asked = None;
        let row = ui.spacing().interact_size.y;
        // A fixed space, so that no name, however long, changes the width.
        ui.allocate_ui_with_layout(
            egui::vec2(VERSION_WIDTH, row),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add_enabled_ui(editable, |ui| {
                    let shown = names.get(current).map(String::as_str).unwrap_or_default();
                    egui::ComboBox::from_id_salt("versions")
                        .selected_text(shown)
                        .width(VERSION_WIDTH)
                        .truncate()
                        .show_ui(ui, |ui| {
                            for (i, name) in names.iter().enumerate() {
                                if ui.selectable_label(i == current, name).clicked() && i != current
                                {
                                    switch = Some(i);
                                }
                            }
                            ui.separator();
                            if ui.button("New version…").clicked() {
                                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                                asked = Some(VersionDialog::New(default_version_name(&names)));
                            }
                            if ui.button("Rename…").clicked() {
                                asked = Some(VersionDialog::Rename(current, shown.to_string()));
                            }
                            if ui
                                .add_enabled(names.len() > 1, egui::Button::new("Delete…"))
                                .clicked()
                            {
                                asked = Some(VersionDialog::Delete(current));
                            }
                        })
                        .response
                        .on_hover_text(format!("{shown}\nVersions of this photo"));
                });
            },
        );
        if asked.is_some() {
            self.version_dialog = asked;
        }
        if let Some(i) = switch {
            self.act(Action::SwitchVersion(i), effects);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pure part of the layout: however wide the bar and however much
    /// the right side holds, the name's room never reaches past the left
    /// side, the right side keeps the right edge, and nothing is negative.
    /// And a name of any length, in the room it is given, is one line of
    /// one row's height that never goes wider than the room.
    #[test]
    fn long_name_keeps_the_bar_one_row() {
        for bar in (640..=2000).step_by(40).map(|w| w as f32) {
            for right in [0.0, 120.0, 300.0, 520.0, 900.0, 2500.0] {
                for used in [0.0, 300.0, 700.0, 1500.0] {
                    let (left, right_at) = share_bar(bar, right, 8.0);
                    assert!(left >= 0.0, "{bar} {right}");
                    assert!(left + 8.0 <= bar.max(8.0) + 0.001);
                    assert!(right_at >= 0.0, "starts inside the bar");
                    if right <= bar {
                        assert!((right_at + right - bar).abs() < 0.001);
                    }
                    if let Some(room) = name_room(left, used, 8.0) {
                        assert!(room >= MIN_NAME_ROOM);
                        assert!(used + 8.0 + room <= left + 0.001, "{bar} {right} {used}");
                    }
                }
            }
        }
        // Too little room: no name, not a squashed one.
        assert_eq!(name_room(100.0, 95.0, 8.0), None);
        assert_eq!(name_room(-5.0, 0.0, 8.0), None);

        // And the label, given its room, stays one line.
        let ctx = egui::Context::default();
        let long = "A very long scan name, repeated again and again ".repeat(12);
        for room in [24.0_f32, 60.0, 180.0, 400.0] {
            let mut measured = None;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let row = ui.spacing().interact_size.y;
                let one_word = ui.add(egui::Label::new("Wp")).rect.height();
                let rect = ui
                    .allocate_ui_with_layout(
                        egui::vec2(room, row),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| ui.add(egui::Label::new(&long).truncate()).rect,
                    )
                    .inner;
                measured = Some((rect, one_word));
            });
            out.textures_delta.clear();
            let (rect, one_word) = measured.unwrap();
            assert!(rect.width() <= room + 0.5, "{room}: {rect:?}");
            assert!(rect.height() <= one_word + 0.5, "{room}: {rect:?}");
        }
    }

    #[test]
    fn the_notices_badge_says_how_many_in_plain_words() {
        assert_eq!(notices_label(1), "\u{26a0} 1 notice");
        assert_eq!(notices_label(2), "\u{26a0} 2 notices");
        assert_eq!(notices_label(4), "\u{26a0} 4 notices");
    }
}
