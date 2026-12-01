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
use pe_engine::ScanType;
use std::path::{Path, PathBuf};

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
pub struct Ticks([bool; Group::ALL.len()]);

impl Ticks {
    fn all() -> Ticks {
        Ticks([true; Group::ALL.len()])
    }

    /// What *Save settings* starts with: the tone groups ticked, and the
    /// conversion's two not (a film stock or a roll's base is saved on
    /// purpose, not by default).
    pub fn for_save() -> Ticks {
        let mut ticks = Ticks::all();
        for group in Group::ALL.into_iter().filter(|g| g.raw_negative_only()) {
            ticks.0[index(group)] = false;
        }
        ticks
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

/// The window the menu has open, if any: one at a time, and only for the
/// photo it was opened on.
#[derive(Clone, Debug, Default)]
pub struct SettingsMenu {
    open: Option<Opened>,
    /// Which widget had the keyboard at the end of the last frame: egui
    /// takes it away itself when Esc is pressed, before the app reads the
    /// key.
    focus: Option<egui::Id>,
}

#[derive(Clone, Debug)]
struct Opened {
    scan: PathBuf,
    window: Window,
}

#[derive(Clone, Debug)]
enum Window {
    Save(NameWindow, Ticks),
    Copy(Ticks),
    /// *Save curves…*: a name alone.
    Curves(NameWindow),
}

impl SettingsMenu {
    /// A window is open: it has the keys (arrows, Esc).
    pub fn any_open(&self) -> bool {
        self.open.is_some()
    }

    /// Remembers who has the keyboard now. Call at the end of each frame.
    pub fn note_focus(&mut self, ctx: &Context) {
        self.focus = ctx.memory(|m| m.focused());
    }

    /// Whether Esc is the window's: one is open, and at the end of the
    /// last frame the keyboard was free or in its own name field (not in
    /// some other text field).
    pub fn takes_escape(&self) -> bool {
        let Some(opened) = &self.open else {
            return false;
        };
        let own = match &opened.window {
            Window::Save(name, _) | Window::Curves(name) => name.edit,
            Window::Copy(_) => None,
        };
        self.focus.is_none_or(|id| Some(id) == own)
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// Tests: the open window's name field.
    #[cfg(test)]
    fn takes_escape_field(&self) -> Option<egui::Id> {
        match &self.open.as_ref()?.window {
            Window::Save(name, _) | Window::Curves(name) => name.edit,
            Window::Copy(_) => None,
        }
    }

    /// Tests: the *Save settings* window, open for `scan`.
    #[cfg(test)]
    pub(crate) fn open_save_for_test(&mut self, scan: &Path) {
        self.open = Some(Opened {
            scan: scan.to_path_buf(),
            window: Window::Save(NameWindow::default(), Ticks::for_save()),
        });
    }

    /// Opens `window` for the photo in `view`, closing any other.
    fn show(&mut self, view: &SettingsView, window: Window) {
        if let Some(scan) = view.scan {
            self.open = Some(Opened {
                scan: scan.to_path_buf(),
                window,
            });
        }
    }
}

/// A name being typed, and whether a save has been asked for with it.
#[derive(Clone, Debug)]
struct NameWindow {
    name: String,
    /// The name field takes the keyboard on the frame the window opens, so
    /// the name can be typed at once; only that frame, or it would take
    /// the keyboard back from everything else.
    focus_pending: bool,
    /// The name as last looked at: a change clears an old problem.
    seen: String,
    /// The save was sent; the window waits for the result with this
    /// number (`PresetsView::saves_asked` when it was sent, plus one), not
    /// for one that was already there.
    sent: Option<u64>,
    /// Why the last attempt did not work.
    problem: Option<String>,
    /// The name field's widget id, as of the last frame.
    edit: Option<egui::Id>,
    /// Where the *Save* button was drawn, for the tests.
    save_rect: Option<egui::Rect>,
}

impl Default for NameWindow {
    fn default() -> Self {
        NameWindow {
            name: String::new(),
            focus_pending: true,
            seen: String::new(),
            sent: None,
            problem: None,
            edit: None,
            save_rect: None,
        }
    }
}

/// What the menu is drawn from.
pub struct SettingsView<'a> {
    pub presets: &'a PresetsView<'a>,
    /// The photo's scan type and channel count: the colour-only groups are
    /// not offered on a grey scan, nor the conversion's on anything but a
    /// raw negative.
    pub scan_type: ScanType,
    pub channels: u8,
    /// The photo can be changed (it is not being left).
    pub editable: bool,
    /// The open photo's scan: a window belongs to it.
    pub scan: Option<&'a Path>,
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
                change = apply_list(ui, view.presets, false, view.scan_type, view.channels);
            });
            if ui.button("Save settings\u{2026}").clicked() {
                state.show(view, Window::Save(NameWindow::default(), Ticks::for_save()));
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
                state.show(view, Window::Copy(Ticks::all()));
                ui.close();
            }
        })
    });
    // A click that closes the menu asks for nothing.
    if shown.inner.response.clicked() && shown.inner.inner.is_some() && change.is_none() {
        change = Some(SettingsChange::List);
    }
    change
}

const NOTHING_FITS: &str = "Nothing in it fits this photo.";
const NO_PREVIOUS: &str = "No other photo has been edited yet.";

/// The presets as buttons: usable ones apply, the others are greyed with
/// their reason. With `only_curves`, those that hold Curves.
fn apply_list(
    ui: &mut Ui,
    presets: &PresetsView,
    only_curves: bool,
    scan_type: ScanType,
    channels: u8,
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
            Ok(preset) if !only_curves && !preset.groups.applies_on(scan_type, channels) => {
                shown += 1;
                ui.add_enabled(false, egui::Button::new(preset.label()))
                    .on_disabled_hover_text(NOTHING_FITS);
            }
            Ok(preset) => {
                shown += 1;
                let hover = match only_curves {
                    true => "Only its curves are used".to_string(),
                    false => holds(&preset.groups),
                };
                if ui.button(preset.label()).on_hover_text(hover).clicked() {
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

/// The window the menu has open. Call every frame. It closes when the
/// photo changes.
pub fn settings_windows(
    ctx: &Context,
    state: &mut SettingsMenu,
    view: &SettingsView,
) -> Option<SettingsChange> {
    let mut opened = state.open.take()?;
    if view.scan != Some(opened.scan.as_path()) {
        return None;
    }
    let mut change = None;
    let offered = Group::offered(view.scan_type, view.channels);
    let keep = match &mut opened.window {
        Window::Save(name, ticks) => {
            let make = |name: String, groups: Vec<Group>| SettingsChange::Save { name, groups };
            name_window(
                ctx,
                &Asking {
                    title: "Save settings",
                    prompt: "Save these settings as:",
                },
                name,
                Some((ticks, &offered)),
                view.presets,
                &make,
                &mut change,
            )
        }
        Window::Curves(name) => {
            let make = |name: String, _: Vec<Group>| SettingsChange::Save {
                name,
                groups: vec![Group::Curves],
            };
            name_window(
                ctx,
                &Asking {
                    title: "Save curves",
                    prompt: "Save the curves as:",
                },
                name,
                None,
                view.presets,
                &make,
                &mut change,
            )
        }
        Window::Copy(ticks) => match view.presets.previous {
            Some(previous) => copy_window(ctx, ticks, previous, view, &mut change),
            // It went away (another photo): nothing to copy from.
            None => false,
        },
    };
    if keep {
        state.open = Some(opened);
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

/// What *Copy from previous photo* offers between `previous` and the open
/// photo: the tone groups both can hold, and the whole conversion (the
/// base with it, never the trim) when both are raw negatives of one
/// channel count and the previous one has a conversion. The film base is
/// not offered on its own: it goes with the conversion.
pub fn copy_offered(previous: &PreviousPhoto, scan_type: ScanType, channels: u8) -> Vec<Group> {
    let whole = scan_type == ScanType::RawNegative
        && previous.raw_negative
        && previous.channels == channels
        && previous.conversion.is_some();
    Group::offered(scan_type, channels)
        .into_iter()
        .filter(|group| !(previous.gray() && group.colour_only()))
        .filter(|group| match group {
            Group::Conversion => whole,
            Group::FilmBase => false,
            _ => true,
        })
        .collect()
}

fn file_name(previous: &PreviousPhoto) -> String {
    previous
        .scan
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn tick_list(ui: &mut Ui, ticks: &mut Ticks, offered: &[Group], copying: bool) {
    for group in offered {
        // A copy takes the film base along with the conversion.
        let label = match (copying, group) {
            (true, Group::Conversion) => "Negative conversion (with film base)",
            _ => group.label(),
        };
        ui.checkbox(&mut ticks.0[index(*group)], label);
    }
}

/// After a save was sent: the window closes when it was made, and shows
/// why when it was not. Only the result of the save it sent counts.
fn settle_save(name: &mut NameWindow, presets: &PresetsView, open: bool) -> bool {
    if open
        && let Some(expected) = name.sent
        && let Some((token, result)) = presets.saved
        && token == expected
    {
        match result {
            Ok(_) => return false,
            Err(why) => {
                name.problem = Some(why.clone());
                name.sent = None;
            }
        }
    }
    open
}

/// What a name window says.
struct Asking {
    title: &'static str,
    prompt: &'static str,
}

/// A window asking for a name, and for Save settings the groups to
/// include too. Returns whether it stays open.
fn name_window(
    ctx: &Context,
    asking: &Asking,
    name: &mut NameWindow,
    mut groups: Option<(&mut Ticks, &[Group])>,
    presets: &PresetsView,
    make: &dyn Fn(String, Vec<Group>) -> SettingsChange,
    change: &mut Option<SettingsChange>,
) -> bool {
    let mut open = true;
    egui::Window::new(asking.title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(asking.prompt);
            let edit = ui.text_edit_singleline(&mut name.name);
            if std::mem::take(&mut name.focus_pending) {
                edit.request_focus();
            }
            name.edit = Some(edit.id);
            note_edit(name);
            let chosen = match &mut groups {
                Some((ticks, offered)) => {
                    ui.add_space(4.0);
                    ui.label("Include:");
                    tick_list(ui, ticks, offered, false);
                    ticks.chosen(offered)
                }
                None => vec![Group::Curves],
            };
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
                && name.sent.is_none();
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let button = ui.add_enabled(ready, egui::Button::new("Save"));
                name.save_rect = Some(button.rect);
                if (button.clicked() || enter) && ready {
                    name.sent = Some(presets.saves_asked + 1);
                    name.problem = None;
                    *change = Some(make(typed.to_string(), chosen));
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
    view: &SettingsView,
    change: &mut Option<SettingsChange>,
) -> bool {
    let offered = copy_offered(previous, view.scan_type, view.channels);
    let mut open = true;
    egui::Window::new("Copy from previous photo")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(format!("Copy from {}:", file_name(previous)));
            tick_list(ui, ticks, &offered, true);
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
    view: &SettingsView,
) -> Option<SettingsChange> {
    let mut change = None;
    ui.horizontal(|ui| {
        let menu = ui.menu_button("Presets \u{25be}", |ui| {
            change = apply_list(ui, view.presets, true, view.scan_type, view.channels);
        });
        if menu.response.clicked() && menu.inner.is_some() && change.is_none() {
            change = Some(SettingsChange::List);
        }
        if ui.small_button("Save curves\u{2026}").clicked() {
            state.show(view, Window::Curves(NameWindow::default()));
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
            scan_type: ScanType::DevelopedPositive,
            channels: 3,
            editable: true,
            scan: Some(Path::new("a.tif")),
        }
    }

    fn nothing() -> PresetsView<'static> {
        PresetsView {
            listed: None,
            listing: false,
            saving: false,
            saves_asked: 0,
            saved: None,
            previous: None,
        }
    }

    /// A raw negative's Save window starts with the tone groups ticked and
    /// the film stock and film base not.
    #[test]
    fn the_save_window_leaves_the_conversion_groups_unticked() {
        let offered = Group::offered(ScanType::RawNegative, 3);
        let chosen = Ticks::for_save().chosen(&offered);
        assert!(!chosen.contains(&Group::Conversion));
        assert!(!chosen.contains(&Group::FilmBase));
        for tone in [
            Group::Balance,
            Group::Levels,
            Group::Curves,
            Group::Saturation,
        ] {
            assert!(chosen.contains(&tone), "{tone:?}");
        }
    }

    /// *Save settings…* and *Save curves…* open with the name field
    /// ready to type in, and don't take the keyboard back afterwards.
    #[test]
    fn a_name_window_opens_with_the_name_field_focused_once() {
        for window in [
            Window::Save(NameWindow::default(), Ticks::all()),
            Window::Curves(NameWindow::default()),
        ] {
            let ctx = Context::default();
            let presets = nothing();
            let mut state = SettingsMenu {
                open: Some(Opened {
                    scan: PathBuf::from("a.tif"),
                    window,
                }),
                ..SettingsMenu::default()
            };
            let frame = |state: &mut SettingsMenu| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 600.0),
                    )),
                    ..egui::RawInput::default()
                };
                let output = ctx.run_ui(input, |ui| {
                    settings_windows(ui.ctx(), state, &view(&presets));
                });
                output.drop_without_applying_deltas();
            };
            frame(&mut state);
            frame(&mut state);
            let own = state.takes_escape_field().unwrap();
            assert_eq!(ctx.memory(|m| m.focused()), Some(own), "not focused");
            // Someone else has the keyboard: the window leaves it there.
            ctx.memory_mut(|m| m.surrender_focus(own));
            frame(&mut state);
            frame(&mut state);
            assert_eq!(ctx.memory(|m| m.focused()), None, "took the keyboard back");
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
        // The click that closes the menu asks for nothing.
        let got = [frame(vec![button(true)]).0, frame(vec![button(false)]).0];
        assert!(!got.contains(&Some(SettingsChange::List)), "{got:?}");
    }

    #[test]
    fn typing_clears_the_reason_the_last_name_was_refused() {
        let mut name = NameWindow {
            name: "Portra".into(),
            seen: "Portra".into(),
            problem: Some("A preset called Portra already exists. Choose another name.".into()),
            ..NameWindow::default()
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
            sent: Some(2),
            ..NameWindow::default()
        };
        let made = Ok(PathBuf::from("x.json"));
        let mut presets = nothing();
        // Still on its way: stays, waiting.
        presets.saving = true;
        assert!(settle_save(&mut name, &presets, true));
        assert_eq!(name.sent, Some(2));
        // An older save's result is not this one's.
        presets.saving = false;
        presets.saves_asked = 1;
        presets.saved = Some((1, &made));
        assert!(settle_save(&mut name, &presets, true));
        assert_eq!(name.sent, Some(2));
        // Refused: stays, with the reason, free to try another name.
        let refused = Err("A preset called x already exists. Choose another name.".to_string());
        presets.saved = Some((2, &refused));
        assert!(settle_save(&mut name, &presets, true));
        assert_eq!(name.sent, None);
        assert_eq!(
            name.problem.as_deref(),
            refused.as_ref().err().map(|s| s.as_str())
        );
        // Made: closes.
        name.sent = Some(3);
        presets.saved = Some((3, &made));
        assert!(!settle_save(&mut name, &presets, true));
    }

    /// Frames of the windows, with pointer events.
    struct Frames {
        ctx: Context,
        state: SettingsMenu,
    }

    impl Frames {
        fn new(window: Window) -> Frames {
            let mut state = SettingsMenu::default();
            state.show(&view(&nothing()), window);
            Frames {
                ctx: Context::default(),
                state,
            }
        }

        fn frame(
            &mut self,
            presets: &PresetsView,
            scan: &'static str,
            events: Vec<egui::Event>,
        ) -> Option<SettingsChange> {
            let input = egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                ..egui::RawInput::default()
            };
            let mut got = None;
            let view = SettingsView {
                scan: Some(Path::new(scan)),
                ..view(presets)
            };
            let output = self.ctx.run_ui(input, |_| {
                got = settings_windows(&self.ctx, &mut self.state, &view);
            });
            output.drop_without_applying_deltas();
            got
        }

        fn save_rect(&self) -> egui::Rect {
            match self.state.open.as_ref().map(|o| &o.window) {
                Some(Window::Save(name, _)) | Some(Window::Curves(name)) => name.save_rect.unwrap(),
                other => panic!("{other:?}"),
            }
        }

        fn click(&mut self, presets: &PresetsView, at: egui::Pos2) -> Vec<SettingsChange> {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let mut got = Vec::new();
            for events in [
                vec![egui::Event::PointerMoved(at)],
                vec![button(true)],
                vec![button(false)],
            ] {
                got.extend(self.frame(presets, "a.tif", events));
            }
            got
        }
    }

    fn named(name: &str) -> NameWindow {
        NameWindow {
            name: name.into(),
            seen: name.into(),
            ..NameWindow::default()
        }
    }

    /// Saving an existing name right after a save that was made: the
    /// result still in the view is the older save's, and must not close
    /// the window or hide the refusal (the code check, I1).
    #[test]
    fn an_older_saves_result_does_not_settle_the_save_just_sent() {
        let mut frames = Frames::new(Window::Save(named("Portra"), Ticks::all()));
        let older = Ok(PathBuf::from("Other.json"));
        let mut presets = nothing();
        presets.saves_asked = 1;
        presets.saved = Some((1, &older));
        for _ in 0..4 {
            frames.frame(&presets, "a.tif", Vec::new());
        }
        let at = frames.save_rect().center();
        let sent = frames.click(&presets, at);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert!(matches!(&sent[0], SettingsChange::Save { name, .. } if name == "Portra"));
        assert!(frames.state.any_open(), "closed on the older result");

        // The reply to that save: refused, and its own message shows.
        let refused =
            Err("A preset called Portra already exists. Choose another name.".to_string());
        presets.saves_asked = 2;
        presets.saved = Some((2, &refused));
        frames.frame(&presets, "a.tif", Vec::new());
        match frames.state.open.as_ref().map(|o| &o.window) {
            Some(Window::Save(name, _)) => {
                assert_eq!(
                    name.problem.as_deref(),
                    refused.as_ref().err().map(|s| s.as_str())
                );
                assert_eq!(name.sent, None);
            }
            other => panic!("{other:?}"),
        }
        // A new try, and its result: made, closed.
        for _ in 0..3 {
            frames.frame(&presets, "a.tif", Vec::new());
        }
        let at = frames.save_rect().center();
        let sent = frames.click(&presets, at);
        assert_eq!(sent.len(), 1);
        let made = Ok(PathBuf::from("Portra.json"));
        presets.saves_asked = 3;
        presets.saved = Some((3, &made));
        frames.frame(&presets, "a.tif", Vec::new());
        assert!(!frames.state.any_open());
    }

    #[test]
    fn a_window_closes_when_the_photo_changes() {
        let mut frames = Frames::new(Window::Copy(Ticks::all()));
        assert!(frames.state.any_open());
        frames.frame(&nothing(), "b.tif", Vec::new());
        assert!(!frames.state.any_open());
        // Save curves too.
        let mut frames = Frames::new(Window::Curves(NameWindow::default()));
        frames.frame(&nothing(), "a.tif", Vec::new());
        assert!(frames.state.any_open());
        frames.frame(&nothing(), "b.tif", Vec::new());
        assert!(!frames.state.any_open());
    }

    #[test]
    fn opening_one_window_closes_the_other() {
        let mut state = SettingsMenu::default();
        let presets = nothing();
        state.show(
            &view(&presets),
            Window::Save(NameWindow::default(), Ticks::all()),
        );
        state.show(&view(&presets), Window::Curves(NameWindow::default()));
        assert!(matches!(
            state.open.as_ref().map(|o| &o.window),
            Some(Window::Curves(_))
        ));
        state.show(&view(&presets), Window::Copy(Ticks::all()));
        assert!(matches!(
            state.open.as_ref().map(|o| &o.window),
            Some(Window::Copy(_))
        ));
        state.close();
        assert!(!state.any_open());
    }
}
