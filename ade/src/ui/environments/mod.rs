//! Other computers: the picker, moving a conversation, linked computers, outside apps
//! (`environment-*.ts*`, `linked-hosts-*.ts*`, `client-access-*.ts*`, `external-mcp-*.ts*`, `handoff-window.tsx`).

mod add;
pub mod client_access;
mod confirm;
pub mod data;
pub mod external_mcp;
mod handoff;
mod handoff_view;
mod job;
pub mod linked;
pub mod model;
mod naming;
mod page;
mod paragraph;
pub mod parts;
mod picker;

use gpui_kit::{App, Window};

pub use external_mcp::{notice, use_in_another_app};
pub use handoff::send_block;
pub use handoff_view::{Handoff, MoveProposal};
pub use job::{Answered, Follow, OfflineCommand, PromptForm, show_job};
pub use page::EnvironmentsSettings;

use crate::ui::data as shared;
use crate::ui::nav::{Go, go};

/// Chooses the computer of a new session in `project`. `cycle` starts at the one after it, `current` marks it.
pub fn pick(project: String, cycle: Option<String>, current: Option<String>, window: &mut Window, cx: &mut App) {
    picker::open(project, cycle, current, window, cx);
}

/// Continues a session on another machine.
pub fn hand_off(session: String, window: &mut Window, cx: &mut App) {
    match shared::session(&session, cx) {
        Some(session) => drop(handoff_view::open(session, None, |_, _| {}, window, cx)),
        None => go(Go::Problem("This conversation is no longer available. Open a conversation and try again.".into()), window, cx),
    }
}

#[cfg(test)]
mod view_tests;
