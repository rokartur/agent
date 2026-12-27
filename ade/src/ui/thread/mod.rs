//! A conversation: its transcript, its header of questions and approvals, its details and side conversations
//! (`thread*.ts*`, `transcript*.ts*`, `tab-content.tsx`, `activity-pill.tsx`, `subagent-bar.tsx`, `side-chat-*.ts*`,
//! `session-*.tsx`, `media*.ts*`, `mcp-app*.ts*`, `read-aloud*.ts*`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Empty, Window};

use super::unbuilt::unbuilt;

pub mod calls;
mod cards;
mod controls;
pub mod conversation;
pub mod earlier;
mod fences;
mod frames;
mod inert;
pub mod links;
pub mod mcp_app;
pub mod mcp_app_host;
mod media;
pub mod mentions;
mod prompt_link;
mod prose;
mod rail;
mod row;
pub mod rows;
pub mod shown;
pub mod side;
pub mod speech;
pub mod times;
mod tools;
mod transcript;

unbuilt!(
    /// A session over its composer, in the chat or in a lane beside it.
    Thread(session: String, lane: bool)
);
unbuilt!(
    /// What a session is: its folder, branch and agent.
    Overview(session: String)
);
unbuilt!(
    /// The subagents of a session.
    Subagents(session: String)
);
unbuilt!(
    /// The card of thread details, beside the lane of the conversation or over it (`thread-details*.tsx`).
    Details(session: String)
);

/// What the session's plugins say in the title bar, None when they say nothing (`ThreadPluginStatus`).
pub fn plugin_status(_session: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Ends a side conversation whose lane was closed, once its draft is saved (`side-chat-actions.ts`).
pub fn close_side(_session: String, _: &mut Window, _: &mut App) {}

/// `element` with the card of a session that opens over it after a rest of the pointer (`SessionHover`).
pub fn hover_card(element: impl IntoElement, _session: &ade_host::window::SessionInfo, _: &mut Window, _: &mut App) -> AnyElement {
    element.into_any_element()
}

/// The chat while no thread is in front of it, though there are some (`NoActiveThreadState`).
pub fn none_active(cx: &mut App) -> AnyElement {
    super::unbuilt::note("Pick a thread to continue", cx).into_any_element()
}
