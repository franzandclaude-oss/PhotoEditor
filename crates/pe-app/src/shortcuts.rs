//! Keyboard shortcuts (plan, Task 13b). Ctrl on Windows, Cmd on macOS.

use eframe::egui::{InputState, Key, KeyboardShortcut, Modifiers};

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
}

/// Every shortcut and what it does. `+` is also accepted as `=`, the same
/// key without Shift on most layouts.
pub const SHORTCUTS: [(KeyboardShortcut, Command); 6] = [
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
];

/// The commands pressed this frame, in order. Each key press is consumed,
/// so nothing else sees it.
pub fn take_commands(input: &mut InputState) -> Vec<Command> {
    let mut commands = Vec::new();
    for (shortcut, command) in &SHORTCUTS {
        // Counts every press of the key this frame, and consumes them all.
        let presses = input.count_and_consume_key(shortcut.modifiers, shortcut.logical_key);
        commands.extend(std::iter::repeat_n(*command, presses));
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, RawInput};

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
