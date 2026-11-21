//! The *Settings* menu at the top of the right-hand panels (Task 18), the
//! windows it opens, and the Curves panel's *Presets* row.
//!
//! Pure drawing: nothing here reads or writes a file. What the menu needs
//! (the list of presets, the previous photo, how the last save ended) comes
//! from [`PresetsView`], and what the user chose goes out as a
//! [`SettingsChange`] for the window to turn into session actions.

use crate::session::{PresetsView, PreviousPhoto};
use crate::settings_presets::{Group, GroupValues, check_name};
use eframe::egui::{self, Align2, Context, Ui};

/// What the user chose.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsChange {
    /// The menu was opened: the list should be read again.
    List,
    Apply(GroupValues),
    Save {
        name: String,
        groups: Vec<Group>,
    },
    Copy(Vec<Group>),
    /// The Curves menu's choice: only its curves apply.
    ApplyCurves(GroupValues),
}

/// Which groups are ticked, in the order of [`Group::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticks([bool; 5]);

impl Ticks {
    fn all() -> Ticks {
        Ticks([true; 5])
    }

    fn of(&self, group: Group) -> bool {
        self.0[index(group)]
    }

    fn chosen(&self, offered: &[Group]) -> Vec<Group> {
        offered
            .iter()
            .copied()
            .filter(|group| self.of(*group))
            .collect()
    }
}

fn index(group: Group) -> usize {
    Group::ALL
        .iter()
        .position(|candidate| *candidate == group)
        .unwrap_or_default()
}

/// The windows the menu opens.
#[derive(Clone, Debug, Default)]
pub struct SettingsMenu {
    window: Option<Window>,
    /// The *Save curves…* window's name, while it is open.
    curves_name: Option<NameWindow>,
}

#[derive(Clone, Debug)]
enum Window {
    Save(NameWindow, Ticks),
    Copy(Ticks),
}

/// A name being typed, and whether a save has been asked for with it.
#[derive(Clone, Debug, Default)]
struct NameWindow {
    name: String,
    /// The name as last looked at: a change clears an old problem.
    seen: String,
    /// The save was sent; the window waits for how it ended.
    sent: bool,
    /// Why the last attempt did not work.
    problem: Option<String>,
}

/// What the menu is drawn from.
pub struct SettingsView<'a> {
    pub presets: &'a PresetsView<'a>,
    /// A grey photo: the colour-only groups are not offered.
    pub gray: bool,
    /// The photo can be changed (it is not being left).
    pub editable: bool,
}

/// What a preset is called in a list, and what is in it.
fn holds(groups: &GroupValues) -> String {
    let names: Vec<&str> = groups.groups().iter().map(|g| g.label()).collect();
    names.join(", ")
}

fn unusable_label(name: &str, why: &str) -> String {
    match name.is_empty() {
        true => why.to_string(),
        false => format!("{name} \u{2014} {why}"),
    }
}

/// The *Settings* button and its menu.
pub fn settings_button(
    ui: &mut Ui,
    state: &mut SettingsMenu,
    view: &SettingsView,
) -> Option<SettingsChange> {
    let mut change = None;
    let shown = ui.add_enabled_ui(view.editable, |ui| {
        ui.menu_button("Settings \u{25be}", |ui| {
            ui.menu_button("Apply settings\u{2026}", |ui| {
                change = apply_list(ui, view.presets, false, view.gray);
            });
            if ui.button("Save settings\u{2026}").clicked() {
                state.window = Some(Window::Save(NameWindow::default(), Ticks::all()));
                ui.close();
            }
            let previous = view.presets.previous;
            let copy = ui.add_enabled(
                previous.is_some(),
                egui::Button::new("Copy from previous photo\u{2026}"),
            );
            if previous.is_none() {
                ui.weak(NO_PREVIOUS);
            }
            if copy.clicked() {
                state.window = Some(Window::Copy(Ticks::all()));
                ui.close();
            }
        })
    });
    if shown.inner.response.clicked() && change.is_none() {
        change = Some(SettingsChange::List);
    }
    change
}

const NOTHING_FITS: &str = "Nothing in it applies to a black-and-white scan.";
const NO_PREVIOUS: &str = "No other photo has been edited yet.";

/// The presets as buttons: usable ones apply, the others are greyed with
/// their reason. With `only_curves`, those that hold Curves.
fn apply_list(
    ui: &mut Ui,
    presets: &PresetsView,
    only_curves: bool,
    gray: bool,
) -> Option<SettingsChange> {
    let mut change = None;
    let Some(listed) = presets.listed else {
        ui.weak("Looking for saved settings\u{2026}");
        return None;
    };
    let mut shown = 0;
    for entry in listed {
        match entry {
            Ok(preset) if only_curves && !preset.groups.holds_curves() => {}
            Ok(preset) if !only_curves && !preset.groups.applies_on(gray) => {
                shown += 1;
                ui.add_enabled(false, egui::Button::new(&preset.name))
                    .on_disabled_hover_text(NOTHING_FITS);
            }
            Ok(preset) => {
                shown += 1;
                let hover = match only_curves {
                    true => "Only its curves are used".to_string(),
                    false => holds(&preset.groups),
                };
                if ui.button(&preset.name).on_hover_text(hover).clicked() {
                    change = Some(match only_curves {
                        true => SettingsChange::ApplyCurves(preset.groups.clone()),
                        false => SettingsChange::Apply(preset.groups.clone()),
                    });
                    ui.close();
                }
            }
            Err((name, why)) if !only_curves => {
                shown += 1;
                ui.add_enabled(false, egui::Button::new(unusable_label(name, why)));
            }
            Err(_) => {}
        }
    }
    if shown == 0 {
        match only_curves {
            true => ui.weak("No saved curves yet."),
            false => ui.weak("No saved settings yet."),
        };
    }
    change
}

/// The windows the menu has open. Call every frame.
pub fn settings_windows(
    ctx: &Context,
    state: &mut SettingsMenu,
    view: &SettingsView,
) -> Option<SettingsChange> {
    let mut change = None;
    let offered = Group::offered(view.gray);
    match state.window.take() {
        None => {}
        Some(Window::Save(mut name, mut ticks)) => {
            let keep = save_window(
                ctx,
                &mut name,
                &mut ticks,
                &offered,
                view.presets,
                &mut change,
            );
            if keep {
                state.window = Some(Window::Save(name, ticks));
            }
        }
        Some(Window::Copy(mut ticks)) => {
            let previous = view.presets.previous;
            let keep = match previous {
                Some(previous) => copy_window(ctx, &mut ticks, previous, view.gray, &mut change),
                // It went away (another photo): nothing to copy from.
                None => false,
            };
            if keep {
                state.window = Some(Window::Copy(ticks));
            }
        }
    }
    if let Some(mut name) = state.curves_name.take() {
        let keep = name_window(
            ctx,
            "Save curves",
            "Save the curves as:",
            &mut name,
            view.presets,
            &mut |name| SettingsChange::Save {
                name,
                groups: vec![Group::Curves],
            },
            &mut change,
        );
        if keep {
            state.curves_name = Some(name);
        }
    }
    change
}

/// A name that has been changed since the last frame is a new name: the
/// reason the last one was refused no longer applies.
fn note_edit(name: &mut NameWindow) {
    if name.name != name.seen {
        name.seen = name.name.clone();
        name.problem = None;
    }
}

fn file_name(previous: &PreviousPhoto) -> String {
    previous
        .scan
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn tick_list(ui: &mut Ui, ticks: &mut Ticks, offered: &[Group]) {
    for group in offered {
        ui.checkbox(&mut ticks.0[index(*group)], group.label());
    }
}

/// Returns whether the window stays open.
fn save_window(
    ctx: &Context,
    name: &mut NameWindow,
    ticks: &mut Ticks,
    offered: &[Group],
    presets: &PresetsView,
    change: &mut Option<SettingsChange>,
) -> bool {
    let mut open = true;
    egui::Window::new("Save settings")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label("Save these settings as:");
            let edit = ui.text_edit_singleline(&mut name.name);
            note_edit(name);
            ui.add_space(4.0);
            ui.label("Include:");
            tick_list(ui, ticks, offered);
            let chosen = ticks.chosen(offered);
            let typed = name.name.trim();
            let problem = match typed.is_empty() {
                true => None,
                false => check_name(typed).err(),
            };
            if let Some(problem) = problem.as_ref().or(name.problem.as_ref()) {
                ui.colored_label(ui.visuals().warn_fg_color, problem);
            }
            let ready = !typed.is_empty()
                && problem.is_none()
                && !chosen.is_empty()
                && !presets.saving
                && !name.sent;
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let save = ui.add_enabled(ready, egui::Button::new("Save")).clicked();
                if (save || enter) && ready {
                    name.sent = true;
                    name.problem = None;
                    *change = Some(SettingsChange::Save {
                        name: typed.to_string(),
                        groups: chosen,
                    });
                }
                if ui.button("Cancel").clicked() {
                    open = false;
                }
            });
        });
    settle_save(name, presets, open)
}

/// After a save was sent: the window closes when it was made, and shows
/// why when it was not.
fn settle_save(name: &mut NameWindow, presets: &PresetsView, open: bool) -> bool {
    if open && name.sent && !presets.saving {
        match presets.saved {
            Some(Ok(_)) => return false,
            Some(Err(why)) => {
                name.problem = Some(why.clone());
                name.sent = false;
            }
            None => {}
        }
    }
    open
}

/// A window asking for a name alone. Returns whether it stays open.
fn name_window(
    ctx: &Context,
    title: &str,
    prompt: &str,
    name: &mut NameWindow,
    presets: &PresetsView,
    make: &mut dyn FnMut(String) -> SettingsChange,
    change: &mut Option<SettingsChange>,
) -> bool {
    let mut open = true;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(prompt);
            let edit = ui.text_edit_singleline(&mut name.name);
            note_edit(name);
            let typed = name.name.trim();
            let problem = match typed.is_empty() {
                true => None,
                false => check_name(typed).err(),
            };
            if let Some(problem) = problem.as_ref().or(name.problem.as_ref()) {
                ui.colored_label(ui.visuals().warn_fg_color, problem);
            }
            let ready = !typed.is_empty() && problem.is_none() && !presets.saving && !name.sent;
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let save = ui.add_enabled(ready, egui::Button::new("Save")).clicked();
                if (save || enter) && ready {
                    name.sent = true;
                    name.problem = None;
                    *change = Some(make(typed.to_string()));
                }
                if ui.button("Cancel").clicked() {
                    open = false;
                }
            });
        });
    settle_save(name, presets, open)
}

fn copy_window(
    ctx: &Context,
    ticks: &mut Ticks,
    previous: &PreviousPhoto,
    gray: bool,
    change: &mut Option<SettingsChange>,
) -> bool {
    let offered = Group::offered(gray || previous.gray);
    let mut open = true;
    egui::Window::new("Copy from previous photo")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(format!("Copy from {}:", file_name(previous)));
            tick_list(ui, ticks, &offered);
            let chosen = ticks.chosen(&offered);
            ui.horizontal(|ui| {
                let copy = ui.add_enabled(!chosen.is_empty(), egui::Button::new("Copy"));
                if copy.clicked() {
                    *change = Some(SettingsChange::Copy(chosen));
                    open = false;
                }
                if ui.button("Cancel").clicked() {
                    open = false;
                }
            });
        });
    open
}

/// The Curves panel's *Presets* menu and *Save curves…* button (call C11),
/// above the plot. Choosing a preset applies only its curves.
pub fn curve_presets_row(
    ui: &mut Ui,
    state: &mut SettingsMenu,
    presets: &PresetsView,
) -> Option<SettingsChange> {
    let mut change = None;
    ui.horizontal(|ui| {
        let menu = ui.menu_button("Presets \u{25be}", |ui| {
            change = apply_list(ui, presets, true, false);
        });
        if menu.response.clicked() && change.is_none() {
            change = Some(SettingsChange::List);
        }
        if ui.small_button("Save curves\u{2026}").clicked() {
            state.curves_name = Some(NameWindow::default());
        }
    });
    change
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::path::PathBuf;

    fn view<'a>(presets: &'a PresetsView<'a>) -> SettingsView<'a> {
        SettingsView {
            presets,
            gray: false,
            editable: true,
        }
    }

    fn nothing() -> PresetsView<'static> {
        PresetsView {
            listed: None,
            listing: false,
            saving: false,
            saved: None,
            previous: None,
        }
    }

    #[test]
    fn opening_the_menu_asks_for_the_list() {
        let ctx = Context::default();
        let presets = nothing();
        let mut state = SettingsMenu::default();
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..egui::RawInput::default()
            };
            let mut got = None;
            let mut rect = egui::Rect::NOTHING;
            let output = ctx.run_ui(input, |ui| {
                got = settings_button(ui, &mut state, &view(&presets));
                rect = ui.min_rect();
            });
            output.drop_without_applying_deltas();
            (got, rect)
        };
        let (first, rect) = frame(Vec::new());
        assert_eq!(first, None);
        let at = rect.left_top() + egui::vec2(8.0, 8.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert_eq!(frame(vec![egui::Event::PointerMoved(at)]).0, None);
        let got = [frame(vec![button(true)]).0, frame(vec![button(false)]).0];
        assert!(got.contains(&Some(SettingsChange::List)), "{got:?}");
    }

    #[test]
    fn typing_clears_the_reason_the_last_name_was_refused() {
        let mut name = NameWindow {
            name: "Portra".into(),
            seen: "Portra".into(),
            sent: false,
            problem: Some("A preset called Portra already exists. Choose another name.".into()),
        };
        note_edit(&mut name);
        assert!(name.problem.is_some(), "the same name keeps its reason");
        name.name.push('2');
        note_edit(&mut name);
        assert_eq!(name.problem, None);
    }

    #[test]
    fn a_save_window_closes_when_the_save_was_made_and_says_why_when_not() {
        let mut name = NameWindow {
            name: "x".into(),
            seen: "x".into(),
            sent: true,
            problem: None,
        };
        let made = Ok(PathBuf::from("x.json"));
        let mut presets = nothing();
        // Still on its way: stays, waiting.
        presets.saving = true;
        assert!(settle_save(&mut name, &presets, true));
        assert!(name.sent);
        // Refused: stays, with the reason, free to try another name.
        presets.saving = false;
        let refused = Err("A preset called x already exists. Choose another name.".to_string());
        presets.saved = Some(&refused);
        assert!(settle_save(&mut name, &presets, true));
        assert!(!name.sent);
        assert_eq!(
            name.problem.as_deref(),
            refused.as_ref().err().map(|s| s.as_str())
        );
        // Made: closes.
        name.sent = true;
        presets.saved = Some(&made);
        assert!(!settle_save(&mut name, &presets, true));
    }
}
