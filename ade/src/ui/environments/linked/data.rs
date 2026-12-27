//! What the views of linked computers read, each answer kept by a key of its own: an event tells only that the list
//! of computers or an agent's request changed, never that another computer's sessions did.

use std::rc::{Rc, Weak};

use ade_host::linked_hosts::{self as host_side, LinkedHostsView, RequestView};
use ade_host::shell::AppHandle;
use gpui_kit::{App, Global};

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

/// The links whose sessions are open here. Asking an idle link for its computer's load would renew the link's days, so
/// the warnings about load ask these alone.
#[derive(Default)]
struct Watched(Vec<(String, Weak<()>)>);

impl Global for Watched {}

/// Counts `link` among them while the answer is kept.
pub fn hold(link: &str, cx: &mut App) -> Rc<()> {
    let held = Rc::new(());
    let watched = &mut cx.default_global::<Watched>().0;
    watched.retain(|(_, held)| held.strong_count() > 0);
    watched.push((link.into(), Rc::downgrade(&held)));
    held
}

pub fn watched(link: &str, cx: &App) -> bool {
    cx.try_global::<Watched>().is_some_and(|watched| watched.0.iter().any(|(id, held)| id == link && held.strong_count() > 0))
}
