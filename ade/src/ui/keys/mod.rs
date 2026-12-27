//! The keymap: the commands, `keybindings.json`, what a key runs where, the shortcut sheet and its settings
//! (`keys*.ts*`, `hotkeys.ts`, `panel-keys.ts`, `shortcuts.tsx`).

use gpui_kit::{App, SharedString, Window};

/// A command by its id, the one `keybindings.json` names: `ade::NewSession`, or `script.<id>.run` of a project.
pub type Command = SharedString;

/// Shows the sheet of keyboard shortcuts.
pub fn sheet(_: &mut Window, _: &mut App) {}

/// The key of a command as a hint shows it, None for one without.
pub fn hint(_command: &str, _: &App) -> Option<SharedString> {
    None
}
