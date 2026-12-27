//! A conversation: its transcript, its header of questions and approvals, its details and side conversations
//! (`thread*.ts*`, `transcript*.ts*`, `tab-content.tsx`, `activity-pill.tsx`, `subagent-bar.tsx`, `side-chat-*.ts*`,
//! `session-*.tsx`, `media*.ts*`, `mcp-app*.ts*`, `read-aloud*.ts*`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Empty, Window};

use super::unbuilt::unbuilt;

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

/// What the session's plugins say in the title bar (`ThreadPluginStatus`).
pub fn plugin_status(_session: &str, _: &mut Window, _: &mut App) -> AnyElement {
    Empty.into_any_element()
}
