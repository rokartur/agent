//! What the views of linked computers read, each answer kept by a key of its own: an event tells only that the list
//! of computers or an agent's request changed, never that another computer's sessions did.

use ade_host::linked_hosts::{self as host_side, LinkedHostsView, RequestView};
use ade_host::shell::AppHandle;
use gpui_kit::App;

use super::model::{Lines, RemoteSession, read_sessions, read_transcript};
use crate::query::{self, Held};

const VIEW: &str = "linked-hosts";

/// The computers linked with this one, read again as the host says they changed.
pub fn view(cx: &mut App) -> Held<LinkedHostsView> {
    query::refresh_on(host_side::CHANGED, VIEW, cx);
    query::refresh_on(host_side::REQUEST, VIEW, cx);
    query::query(VIEW, |app| async move { host_side::linked_hosts_view(app.state()).await }, cx)
}

/// A change answers with the view as it is now.
pub fn show(view: LinkedHostsView, cx: &mut App) {
    query::set(VIEW, view, cx);
}

pub fn reread(cx: &mut App) {
    query::invalidate(VIEW, cx);
}

/// What the agent of `session` asked for.
pub fn requests(session: &str, cx: &mut App) -> Held<Vec<RequestView>> {
    query::refresh_on(host_side::REQUEST, "linked-requests/", cx);
    let id = session.to_string();
    let ask = move |app: AppHandle| {
        let id = id.clone();
        async move { host_side::linked_hosts_requests(app.state(), Some(id)).await }
    };
    query::query(format!("linked-requests/{session}"), ask, cx)
}

/// The sessions of a linked computer.
pub fn sessions(link: &str, cx: &mut App) -> Held<Vec<RemoteSession>> {
    let id = link.to_string();
    let ask = move |app: AppHandle| {
        let id = id.clone();
        async move { host_side::linked_hosts_sessions(app.state(), id).await.map(|sessions| read_sessions(&sessions)) }
    };
    query::query(format!("linked-sessions/{link}"), ask, cx)
}

/// What a linked computer's session holds, and whether a turn runs in it.
pub fn records(link: &str, session: &str, cx: &mut App) -> Held<(Lines, bool)> {
    let asked = (link.to_string(), session.to_string());
    let ask = move |app: AppHandle| {
        let (link, session) = asked.clone();
        async move { host_side::linked_hosts_records(app.state(), link, session, None).await.map(|records| read_transcript(&records)) }
    };
    query::query(format!("linked-records/{link}/{session}"), ask, cx)
}
