//! Where a sign-in or an install runs: the dialog with a terminal of its own (`provider-auth-terminal.tsx`).

use ade_host::providers::TerminalCommand;
use gpui_kit::{App, Window};

/// Runs `command` in a dialog; `closed` hears whether it had succeeded.
pub fn open(command: TerminalCommand, closed: impl Fn(bool, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let _ = command;
    closed(false, window, cx);
}
