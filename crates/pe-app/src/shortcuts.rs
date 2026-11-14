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
}

/// Every shortcut and what it does. `+` is also accepted as `=`, the same
/// key without Shift on most layouts. A press is given the first shortcut
/// here that it matches, and Shift is ignored unless a shortcut asks for
/// it, so Redo (Shift+Z) must come before Undo (Z).
pub const SHORTCUTS: [(KeyboardShortcut, Command); 11] = [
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
];

/// What a key press asks for, if anything.
fn command_for(event: &Event) -> Option<Command> {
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
        .find(|(shortcut, _)| {
            shortcut.logical_key == *key && modifiers.matches_logically(shortcut.modifiers)
        })
        .map(|(_, command)| *command)
}

/// The commands pressed this frame, in the order they were pressed. Each
/// press that is a shortcut is consumed, so nothing else sees it; every
/// repeat counts.
pub fn take_commands(input: &mut InputState) -> Vec<Command> {
    let mut commands = Vec::new();
    input.events.retain(|event| match command_for(event) {
        Some(command) => {
            commands.push(command);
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
