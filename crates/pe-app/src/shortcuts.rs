//! Keyboard shortcuts (plan, Task 13b). Ctrl on Windows, Cmd on macOS.

use eframe::egui::{Event, InputState, Key, KeyboardShortcut, Modifiers};

/// Something the user asked for from the keyboard or the toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    /// The whole photo in the window.
    Fit,
    /// 100%: one pixel of the photo per pixel of the screen.
    ActualPixels,
    ZoomIn,
    ZoomOut,
    /// A quarter turn clockwise.
    RotateCw,
    /// A quarter turn anticlockwise.
    RotateCcw,
    Undo,
    Redo,
    /// The export window.
    Export,
    /// Opens or closes the before-and-after split view (Task 17).
    ToggleSplit,
    /// Unfolds a tool panel and scrolls the panel column to its title
    /// (Task 19).
    ShowPanel(PanelTarget),
}

/// The tool panels a shortcut can take you to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTarget {
    Levels,
    Curves,
    ColourBalance,
    /// The "Saturation & Vibrance" panel.
    Saturation,
    BlackAndWhite,
    /// The Negative Conversion panel (raw negatives only; Cmd/Ctrl+Shift+N).
    Conversion,
}

/// Every shortcut and what it does. `+` is also accepted as `=`, the same
/// key without Shift on most layouts. A press is given the first shortcut
/// here that it matches, and Shift is ignored unless a shortcut asks for
/// it, so Redo (Shift+Z) must come before Undo (Z), and Cmd+Alt+Shift+B
/// before Cmd+B.
pub const SHORTCUTS: [(KeyboardShortcut, Command); 18] = [
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::O),
        Command::Open,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0),
        Command::Fit,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::Num1),
        Command::ActualPixels,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::Plus),
        Command::ZoomIn,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::Equals),
        Command::ZoomIn,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::Minus),
        Command::ZoomOut,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::CloseBracket),
        Command::RotateCw,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::OpenBracket),
        Command::RotateCcw,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z),
        Command::Redo,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::Z),
        Command::Undo,
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::E),
        Command::Export,
    ),
    // Photoshop's keys for the tools (design 11.3). Colour balance is
    // Cmd+B and Black-and-white is Cmd+Alt+Shift+B: egui ignores a
    // press's extra Alt and Shift, so the longer one is checked first.
    (
        KeyboardShortcut::new(
            Modifiers::COMMAND
                .plus(Modifiers::ALT)
                .plus(Modifiers::SHIFT),
            Key::B,
        ),
        Command::ShowPanel(PanelTarget::BlackAndWhite),
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::B),
        Command::ShowPanel(PanelTarget::ColourBalance),
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::L),
        Command::ShowPanel(PanelTarget::Levels),
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::M),
        Command::ShowPanel(PanelTarget::Curves),
    ),
    (
        KeyboardShortcut::new(Modifiers::COMMAND, Key::U),
        Command::ShowPanel(PanelTarget::Saturation),
    ),
    // Negative Conversion: raw negatives only (the app ignores it on
    // anything else). There is no Cmd+N, and a press needs the Shift to match.
    (
        KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::N),
        Command::ShowPanel(PanelTarget::Conversion),
    ),
    // Shift+\ is the pipe key to egui. The bare backslash is not here:
    // holding it shows the before picture, read as a key held.
    (
        KeyboardShortcut::new(Modifiers::SHIFT, Key::Pipe),
        Command::ToggleSplit,
    ),
];

/// What a key press asks for, if anything. `typing`: a text field has the
/// keyboard, so a shortcut that is only Shift and a key, which would type,
/// is not one.
fn command_for(event: &Event, typing: bool) -> Option<Command> {
    let Event::Key {
        key,
        modifiers,
        pressed: true,
        ..
    } = event
    else {
        return None;
    };
    SHORTCUTS
        .iter()
        .filter(|(shortcut, _)| !typing || shortcut.modifiers.command)
        .find(|(shortcut, _)| {
            shortcut.logical_key == *key && modifiers.matches_logically(shortcut.modifiers)
        })
        .map(|(_, command)| *command)
}

/// The commands pressed this frame, in the order they were pressed. Each
/// press that is a shortcut is consumed, so nothing else sees it; every
/// repeat counts.
pub fn take_commands(input: &mut InputState) -> Vec<Command> {
    take_commands_while(input, false)
}

/// [`take_commands`], where `typing` says a text field has the keyboard:
/// a shortcut without Ctrl/Cmd (Shift+\) is then the field's own key, and
/// is left alone.
pub fn take_commands_while(input: &mut InputState, typing: bool) -> Vec<Command> {
    let mut commands = Vec::new();
    input
        .events
        .retain(|event| match command_for(event, typing) {
            Some(command) => {
                // Holding Shift+\ must not flip the split many times a
                // second, nor holding a panel's shortcut fold and unfold
                // it: their repeats are consumed and do nothing.
                let repeat = matches!(event, Event::Key { repeat: true, .. });
                let once = matches!(command, Command::ToggleSplit | Command::ShowPanel(_));
                if !(repeat && once) {
                    commands.push(command);
                }
                false
            }
            None => true,
        });
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, RawInput};

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn commands_for(events: Vec<Event>) -> Vec<Command> {
        let ctx = Context::default();
        ctx.begin_pass(RawInput {
            events,
            ..RawInput::default()
        });
        let commands = ctx.input_mut(take_commands);
        // The pass made the font texture; there is no GPU to hand it to.
        ctx.end_pass().textures_delta.clear();
        commands
    }

    /// Every entry, pressed with exactly its own keys, gives its own
    /// command: egui matches loosely (extra Shift and Alt are ignored), so
    /// an entry placed after a looser one would never be reached.
    #[test]
    fn shortcut_table_first_match_wins() {
        for (shortcut, command) in SHORTCUTS {
            assert_eq!(
                commands_for(vec![press(shortcut.logical_key, shortcut.modifiers)]),
                [command],
                "{:?} + {:?}",
                shortcut.modifiers,
                shortcut.logical_key
            );
        }
        // The panels' shortcuts are all there.
        let shown: Vec<PanelTarget> = SHORTCUTS
            .iter()
            .filter_map(|(_, c)| match c {
                Command::ShowPanel(p) => Some(*p),
                _ => None,
            })
            .collect();
        for target in [
            PanelTarget::Levels,
            PanelTarget::Curves,
            PanelTarget::ColourBalance,
            PanelTarget::Saturation,
            PanelTarget::BlackAndWhite,
            PanelTarget::Conversion,
        ] {
            assert!(shown.contains(&target), "{target:?} has no shortcut");
        }
        // Cmd+B and Cmd+Alt+Shift+B are different panels.
        let c = Modifiers::COMMAND;
        assert_eq!(
            commands_for(vec![press(Key::B, c)]),
            [Command::ShowPanel(PanelTarget::ColourBalance)]
        );
    }

    /// The panel shortcuts still work while a text field has the keyboard,
    /// as stage 1's other Cmd shortcuts do.
    #[test]
    fn panel_shortcuts_work_while_typing() {
        let (commands, left) = commands_while(vec![press(Key::L, Modifiers::COMMAND)], true);
        assert_eq!(commands, [Command::ShowPanel(PanelTarget::Levels)]);
        assert_eq!(left, 0);
    }

    #[test]
    fn each_shortcut_gives_its_command() {
        let c = Modifiers::COMMAND;
        assert_eq!(commands_for(vec![press(Key::O, c)]), [Command::Open]);
        assert_eq!(commands_for(vec![press(Key::Num0, c)]), [Command::Fit]);
        assert_eq!(
            commands_for(vec![press(Key::Num1, c)]),
            [Command::ActualPixels]
        );
        assert_eq!(commands_for(vec![press(Key::Plus, c)]), [Command::ZoomIn]);
        assert_eq!(commands_for(vec![press(Key::Equals, c)]), [Command::ZoomIn]);
        assert_eq!(commands_for(vec![press(Key::Minus, c)]), [Command::ZoomOut]);
    }

    #[test]
    fn rotation_and_undo_have_shortcuts() {
        let c = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(
            commands_for(vec![press(Key::CloseBracket, c)]),
            [Command::RotateCw]
        );
        assert_eq!(
            commands_for(vec![press(Key::OpenBracket, c)]),
            [Command::RotateCcw]
        );
        assert_eq!(commands_for(vec![press(Key::Z, c)]), [Command::Undo]);
        assert_eq!(commands_for(vec![press(Key::E, c)]), [Command::Export]);
        // Shift+Z is redo, and only redo.
        assert_eq!(commands_for(vec![press(Key::Z, cs)]), [Command::Redo]);
    }

    #[test]
    fn presses_keep_their_order() {
        let c = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(
            commands_for(vec![
                press(Key::Z, c),
                press(Key::Z, cs),
                press(Key::Z, c),
                press(Key::CloseBracket, c),
            ]),
            [
                Command::Undo,
                Command::Redo,
                Command::Undo,
                Command::RotateCw
            ]
        );
    }

    #[test]
    fn keys_without_the_command_modifier_do_nothing() {
        let none = Modifiers::NONE;
        assert!(commands_for(vec![press(Key::O, none), press(Key::Num0, none)]).is_empty());
    }

    #[test]
    fn repeated_presses_each_count() {
        let c = Modifiers::COMMAND;
        assert_eq!(
            commands_for(vec![press(Key::Plus, c), press(Key::Plus, c)]),
            [Command::ZoomIn, Command::ZoomIn]
        );
    }

    fn commands_while(events: Vec<Event>, typing: bool) -> (Vec<Command>, usize) {
        let ctx = Context::default();
        ctx.begin_pass(RawInput {
            events,
            ..RawInput::default()
        });
        let commands = ctx.input_mut(|i| take_commands_while(i, typing));
        let left = ctx.input(|i| i.events.len());
        ctx.end_pass().textures_delta.clear();
        (commands, left)
    }

    /// A repeat of Shift+\ (the keys held down) toggles the split only
    /// once.
    #[test]
    fn a_repeat_of_shift_backslash_toggles_only_once() {
        let shift = Modifiers::SHIFT;
        let repeat = Event::Key {
            key: Key::Pipe,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: shift,
        };
        let (commands, left) =
            commands_while(vec![press(Key::Pipe, shift), repeat.clone(), repeat], false);
        assert_eq!(commands, [Command::ToggleSplit]);
        assert_eq!(left, 0, "the repeats are consumed too");
        // Zoom and the rest still repeat.
        assert_eq!(
            commands_for(vec![press(Key::Plus, Modifiers::COMMAND); 2]).len(),
            2
        );
    }

    /// Holding a panel's shortcut counts once, so the panel does not fold
    /// and unfold over and over.
    #[test]
    fn a_held_panel_shortcut_counts_once() {
        let cmd = Modifiers::COMMAND;
        let repeat = Event::Key {
            key: Key::M,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: cmd,
        };
        let (commands, left) =
            commands_while(vec![press(Key::M, cmd), repeat.clone(), repeat], false);
        assert_eq!(commands, [Command::ShowPanel(PanelTarget::Curves)]);
        assert_eq!(left, 0, "the repeats are consumed too");
    }

    /// Shift+\ (which egui reports as the pipe key) opens and closes the
    /// split view. The bare key is not a command: holding it is read as a
    /// key held.
    #[test]
    fn shift_backslash_toggles_the_split_view() {
        let shift = Modifiers::SHIFT;
        assert_eq!(
            commands_for(vec![press(Key::Pipe, shift)]),
            [Command::ToggleSplit]
        );
        assert!(commands_for(vec![press(Key::Backslash, Modifiers::NONE)]).is_empty());
        assert!(commands_for(vec![press(Key::Pipe, Modifiers::NONE)]).is_empty());
        // Redo is still Shift+Cmd+Z, not this.
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(commands_for(vec![press(Key::Z, cs)]), [Command::Redo]);
    }

    /// While a text field has the keyboard, Shift+\ is the field's: no
    /// command, and the press is left for it. The Ctrl/Cmd shortcuts still
    /// work.
    #[test]
    fn shift_backslash_is_ignored_while_typing() {
        let shift = Modifiers::SHIFT;
        assert_eq!(
            commands_while(vec![press(Key::Pipe, shift)], true),
            (vec![], 1)
        );
        assert_eq!(
            commands_while(vec![press(Key::Pipe, shift)], false),
            (vec![Command::ToggleSplit], 0)
        );
        assert_eq!(
            commands_while(vec![press(Key::Z, Modifiers::COMMAND)], true),
            (vec![Command::Undo], 0)
        );
    }
}

#[cfg(test)]
mod focus {
    //! Whether clicking things leaves a widget holding the keyboard: the
    //! strip's arrow keys only step when nothing does.
    use eframe::egui::{self, Context, Event, PointerButton, Pos2, RawInput, Rect, Sense};

    fn click_at(ctx: &Context, at: Pos2, draw: &dyn Fn(&mut egui::Ui)) {
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        for events in [
            vec![Event::PointerMoved(at)],
            vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }],
            vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
            vec![],
        ] {
            let input = RawInput {
                screen_rect: Some(screen),
                events,
                ..RawInput::default()
            };
            let mut out = ctx.run_ui(input, |ui| draw(ui));
            out.textures_delta.clear();
        }
    }

    #[test]
    fn clicking_a_button_or_a_cell_leaves_nothing_focused() {
        let clicks = std::cell::Cell::new(0);
        let ctx = Context::default();
        let button = |ui: &mut egui::Ui| {
            if ui.button("Open…").clicked() {
                clicks.set(clicks.get() + 1);
            }
        };
        click_at(&ctx, Pos2::new(20.0, 15.0), &button);
        let after_button = ctx.memory(|m| m.focused());

        let ctx = Context::default();
        let cell = |ui: &mut egui::Ui| {
            let (_, a) = ui.allocate_exact_size(egui::vec2(100.0, 100.0), Sense::click());
            let (_, b) = ui.allocate_exact_size(egui::vec2(300.0, 300.0), Sense::click_and_drag());
            if a.clicked() || b.clicked() {
                clicks.set(clicks.get() + 1);
            }
        };
        click_at(&ctx, Pos2::new(40.0, 40.0), &cell);
        let after_cell = ctx.memory(|m| m.focused());
        click_at(&ctx, Pos2::new(100.0, 200.0), &cell);
        let after_viewer = ctx.memory(|m| m.focused());
        // Each click landed, and left nothing holding the keyboard.
        assert_eq!(clicks.get(), 3);
        assert_eq!((after_button, after_cell, after_viewer), (None, None, None));
    }
}
