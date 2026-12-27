//! A conversation: its transcript, its header of questions and approvals, its details and side conversations
//! (`thread*.ts*`, `transcript*.ts*`, `tab-content.tsx`, `activity-pill.tsx`, `subagent-bar.tsx`, `side-chat-*.ts*`,
//! `session-*.tsx`, `media*.ts*`, `mcp-app*.ts*`, `read-aloud*.ts*`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Empty, Window};

use super::unbuilt::unbuilt;
pub use session::{Overview, Thread, none_active};
pub use subagents::Subagents;

mod agents;
pub mod calls;
mod cards;
pub mod children;
mod controls;
pub mod conversation;
pub mod earlier;
mod fences;
mod frames;
pub mod ground;
mod inert;
pub mod links;
pub mod mcp_app;
pub mod mcp_app_host;
pub mod media;
pub mod mentions;
mod now;
mod prompt_link;
mod prose;
mod rail;
mod rewind;
mod row;
pub mod rows;
pub mod shown;
pub mod session;
pub mod side;
mod side_head;
mod slots;
pub mod speech;
mod subagents;
pub mod times;
mod tools;
mod transcript;

unbuilt!(
    /// The card of thread details, beside the lane of the conversation or over it (`thread-details*.tsx`).
    Details(session: String)
);

/// What the session's plugins say in the title bar, None when they say nothing (`ThreadPluginStatus`).
pub fn plugin_status(_session: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Ends a side conversation whose lane was closed, once its draft is saved (`side-chat-actions.ts`).
pub fn close_side(session: String, _: &mut Window, cx: &mut App) {
    side::close(session, cx).detach();
}

/// `element` with the card of a session that opens over it after a rest of the pointer (`SessionHover`).
pub fn hover_card(element: impl IntoElement, _session: &ade_host::window::SessionInfo, _: &mut Window, _: &mut App) -> AnyElement {
    element.into_any_element()
}

#[cfg(test)]
mod tests {
    use ade_host::window::SessionInfo;

    /// A session of this computer that has said something.
    pub fn session(id: &str) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            title: "Fix the card".into(),
            project: "/tmp/project".into(),
            cwd: "/tmp/project".into(),
            remote_cwd: None,
            remote_host: None,
            transfer: None,
            side_parent: None,
            private: None,
            folder: "~/project".into(),
            branch: Some("main".into()),
            pull_requests: None,
            pristine: false,
            command: Vec::new(),
        }
    }
}
