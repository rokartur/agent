//! Other computers: the picker, moving a conversation, linked computers, outside apps
//! (`environment-*.ts*`, `linked-hosts-*.ts*`, `client-access-*.ts*`, `external-mcp-*.ts*`, `handoff-window.tsx`).

use gpui_kit::{App, Window};

/// Chooses the computer of a new session in `project`. `cycle` starts at the one after it, `current` marks it.
pub fn pick(_project: String, _cycle: Option<String>, _current: Option<String>, _: &mut Window, _: &mut App) {}

/// Continues a session on another machine.
pub fn hand_off(_session: String, _: &mut Window, _: &mut App) {}

/// How another app uses Agent's tools.
pub fn use_in_another_app(_: &mut Window, _: &mut App) {}

/// The line under the title bar about an outside app that may control Agent, None without one (`ExternalMcpNotice`).
pub fn notice(_: &mut Window, _: &mut App) -> Option<gpui_kit::AnyElement> {
    None
}
