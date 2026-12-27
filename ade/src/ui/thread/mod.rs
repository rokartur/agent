//! A conversation: its transcript, its header of questions and approvals, its details and side conversations
//! (`thread*.ts*`, `transcript*.ts*`, `tab-content.tsx`, `activity-pill.tsx`, `subagent-bar.tsx`, `side-chat-*.ts*`,
//! `session-*.tsx`, `media*.ts*`, `mcp-app*.ts*`, `read-aloud*.ts*`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

pub use details::Details;
pub use session::{Overview, Thread, none_active};
pub use subagents::Subagents;

mod agents;
pub mod calls;
pub mod card;
mod cards;
pub mod children;
mod clone;
mod controls;
pub mod conversation;
pub mod details;
pub mod earlier;
mod diagram;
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
pub mod permission;
pub mod plugins;
#[cfg(all(feature = "driver", target_os = "macos"))]
pub mod probe;
mod prompt_link;
pub mod prose;
mod rail;
pub mod reply;
mod rewind;
mod row;
pub mod rows;
pub mod shown;
pub mod session;
pub mod side;
mod side_head;
pub mod speech;
mod subagents;
pub mod times;
mod tools;
mod transcript;
mod ui_block;

/// What the session's plugins say in the title bar, None when they say nothing (`ThreadPluginStatus`).
pub fn plugin_status(session: &str, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    plugins::indicator(session, window, cx)
}

/// Ends a side conversation whose lane was closed, once its draft is saved (`side-chat-actions.ts`).
pub fn close_side(session: String, _: &mut Window, cx: &mut App) {
    side::close(session, cx).detach();
}

/// `element` with the card of a session that opens over it after a rest of the pointer (`SessionHover`).
pub fn hover_card(element: impl IntoElement, session: &ade_host::window::SessionInfo, _: &mut Window, _: &mut App) -> AnyElement {
    card::hovered("session-hover", element, card::of(session))
}

/// The transcript alone of a session that runs, whose links open nothing.
pub fn streaming(conversation: gpui_kit::Entity<conversation::Conversation>, window: &mut Window, cx: &mut App) -> gpui_kit::AnyView {
    let shown = cx.new(|cx| {
        let mut transcript = transcript::Transcript::new(conversation, window, cx);
        transcript.on_link = std::rc::Rc::new(|_: &str, _: bool, _: &mut Window, _: &mut App| {});
        transcript
    });
    shown.into()
}

/// The conversation of an archived session, read-only: its links open nothing. None for a session without rows.
pub fn archived(id: &str, records: std::rc::Rc<ade_host::thread::Transcript>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let key = gpui_kit::SharedString::from(format!("archived {id}"));
    let shown = window.use_keyed_state(key, cx, |window, cx| {
        let conversation = conversation::stored(id, &records, cx);
        let mut transcript = transcript::Transcript::new(conversation, window, cx);
        (transcript.tool_calls, transcript.on_link) = (records.tool_calls, std::rc::Rc::new(|_: &str, _: bool, _: &mut Window, _: &mut App| {}));
        transcript.sync(cx);
        transcript
    });
    let any = !shown.read(cx).conversation.read(cx).rows().is_empty();
    any.then(|| shown.into_any_element())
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
