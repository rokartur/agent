//! What the forge views ask the host for, each under one key that every view shares, and the watches on pull requests
//! (`forge-ipc.ts`, `forge-watch.ts`). A watch is the host's: its own thread reads the pull request and wakes the
//! session. A view starts and stops one and hears a `forge-watch` event for each change it found, to show it. The event
//! wakes nobody, so nothing here sends a prompt.

use std::collections::BTreeMap;

use ade_host::forge::{self, ForgeGitStatus, ForgeItem, ForgeKind, ForgeLink, ForgeQuery, ForgeRepo, ForgeRow, ForgeScope, ForgeSettings, ForgeWatchEvent, ForgeWatchState};
use ade_host::shell::AppHandle;
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Subscription, Task, Window};
use serde_json::Value;

use super::model::{kind_id, not_started, watch_key, watch_note};
use crate::host;
use crate::query::{self, Held};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::nav::Forge;

pub const SETTINGS: &str = "forge-settings";
pub const HOSTS: &str = "forge-hosts";
const WATCHES: &str = "forge-watches";

pub fn host_kind(kind: Forge) -> ForgeKind {
    match kind {
        Forge::PullRequests => ForgeKind::PullRequests,
        Forge::Issues => ForgeKind::Issues,
    }
}

pub fn settings(cx: &mut App) -> Held<ForgeSettings> {
    query::blocking(SETTINGS, |app: AppHandle| forge::forge_settings(app.state()), cx)
}

/// Writes the settings; what was kept answers for them from then on.
pub fn save_settings(settings: ForgeSettings, cx: &mut App) -> Task<Result<ForgeSettings, String>> {
    let saving = host::blocking(move |app| forge::forge_settings_save(app.state(), settings), cx);
    cx.spawn(async move |cx| {
        let kept = saving.await?;
        cx.update(|cx| query::set(SETTINGS, kept.clone(), cx));
        Ok(kept)
    })
}

pub fn links_key(session: &str) -> String {
    format!("forge-links/{session}")
}

pub fn links(session: &str, cx: &mut App) -> Held<Vec<ForgeLink>> {
    let id = session.to_string();
    query::query(links_key(session), move |app: AppHandle| forge::forge_links(app.state(), id.clone()), cx)
}

pub fn item_key(session: &str, kind: Forge, number: u64) -> String {
    format!("forge-item/{session}/{}/{number}", kind_id(kind))
}

pub fn item(session: &str, kind: Forge, number: u64, cx: &mut App) -> Held<ForgeItem> {
    let id = session.to_string();
    query::query(item_key(session, kind, number), move |app: AppHandle| forge::forge_item(app.state(), id.clone(), host_kind(kind), number), cx)
}

/// Every list of a session's page, whatever its kind, state and repository.
pub fn lists_key(session: &str) -> String {
    format!("forge/{session}/")
}

/// The rows of `scope`, as the page of `session` shows them.
pub fn rows(session: &str, scope: &ForgeScope, kind: Forge, state: &str, cx: &mut App) -> Held<Vec<ForgeRow>> {
    let (scope, wanted) = (scope.clone(), state.to_string());
    let dir = if let ForgeScope::Project(dir) = &scope { dir.as_str() } else { "" };
    let key = format!("{}{}/{state}/{dir}", lists_key(session), kind_id(kind));
    query::query(key, move |app: AppHandle| forge::forge_query(app.state(), scope.clone(), host_kind(kind), ForgeQuery { state: wanted.clone(), ..ForgeQuery::default() }), cx)
}

pub fn repo(session: &str, scope: &ForgeScope, cx: &mut App) -> Held<ForgeRepo> {
    let scope = scope.clone();
    let dir = if let ForgeScope::Project(dir) = &scope { dir.as_str() } else { "" };
    query::query(format!("forge-repo/{session}/{dir}"), move |app: AppHandle| forge::forge_repo(app.state(), scope.clone()), cx)
}

pub fn git_key(session: &str) -> String {
    format!("forge-git/{session}")
}

pub fn git_status(session: &str, cx: &mut App) -> Held<ForgeGitStatus> {
    let id = session.to_string();
    query::query(git_key(session), move |app: AppHandle| forge::forge_git_status(app.state(), ForgeScope::Session(id.clone())), cx)
}

/// Opens a page in the browser. What the system said when it could not shows as a toast.
pub fn open_link(session: &str, url: &str, window: &mut Window, cx: &mut App) {
    let (session, url) = (session.to_string(), url.to_string());
    let opening = host::call(|app| async move { ade_host::thread::open_link(app.state(), session, url).await }, cx);
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = opening.await {
                let _ = cx.update(|window, cx| toast_stack::show(Toast::error(error), window, cx));
            }
        })
        .detach();
}

/// Links the session to the item, or takes the link away, and reads again what shows it.
pub fn set_linked(session: &str, kind: Forge, number: u64, linked: bool, cx: &mut App) -> Task<Result<(), String>> {
    let id = session.to_string();
    let act = move |app: AppHandle| if linked { forge::link_session(app.state(), id, host_kind(kind), number) } else { forge::unlink_session(app.state(), id, host_kind(kind), number) };
    let (writing, session) = (host::blocking(act, cx), session.to_string());
    cx.spawn(async move |cx| {
        let written = writing.await;
        cx.update(|cx| {
            query::invalidate(&links_key(&session), cx);
            query::invalidate(&item_key(&session, kind, number), cx);
        });
        written
    })
}

/// The watches that run, kept current by the host's events, and why others ended: the event is the only place that says
/// it, once the watch is off the list.
pub struct Watching {
    running: Held<Vec<ForgeWatchState>>,
    ended: BTreeMap<String, String>,
    _heard: [Subscription; 3],
}

struct Shared(Entity<Watching>);

impl Global for Shared {}

/// The watches of the app. A view that shows one holds this and observes it.
pub fn watching(cx: &mut App) -> Entity<Watching> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    // Asking also brings the saved watches back once per run, for an app whose start did not.
    let running = query::query(WATCHES, |app: AppHandle| forge::forge_watches(app.clone(), app.state()), cx);
    let watching = cx.new(|cx| {
        let heard = [
            query::watch(&running, cx),
            host::on("forge-watch", cx, |this: &mut Watching, event: ForgeWatchEvent, cx| this.heard(event, cx)),
            host::on("forge-links-changed", cx, |_, session: String, cx| {
                query::invalidate(&links_key(&session), cx);
                query::invalidate(&format!("forge-item/{session}/issues/"), cx);
            }),
        ];
        Watching { running, ended: BTreeMap::new(), _heard: heard }
    });
    cx.set_global(Shared(watching.clone()));
    watching
}

impl Watching {
    /// What names the watch is read again, and why it ended is kept.
    fn heard(&mut self, event: ForgeWatchEvent, cx: &mut Context<Self>) {
        if !event.ended.is_empty() {
            self.ended.insert(watch_key(&event.session, event.number), event.ended);
        }
        query::invalidate(WATCHES, cx);
        query::invalidate(&links_key(&event.session), cx);
        query::invalidate(&format!("forge-item/{}/", event.session), cx);
        cx.notify();
    }

    /// What the watch of `number` for `session` says: empty when there is nothing to add to "Watching".
    pub fn note(&self, session: &str, number: u64, cx: &App) -> SharedString {
        let state = self.running.data(cx).and_then(|states| states.iter().find(|state| state.session == session && state.number == number));
        watch_note(state, self.ended.get(&watch_key(session, number)).map(String::as_str)).into()
    }
}

/// Starts or stops a watch. The host refuses with its reason (no remote, a host it cannot watch, the limit). One that
/// did not start without failing, for a pull request that already merged or closed, answers with the reason.
pub fn toggle_watch(session: &str, number: u64, on: bool, cx: &mut App) -> Task<Result<String, String>> {
    let (id, key) = (session.to_string(), watch_key(session, number));
    let asked = host::call(move |app| async move { forge::forge_watch(app.clone(), app.state(), id, number, on).await }, cx);
    let watching = watching(cx);
    cx.spawn(async move |cx| {
        let result = asked.await?;
        // A watch the user starts or stops again is not the one that ended: what it said then goes.
        watching.update(cx, |watching, cx| {
            watching.ended.remove(&key);
            cx.notify();
        });
        cx.update(|cx| query::invalidate(WATCHES, cx));
        Ok(not_started(on, &result))
    })
}

/// The JSON of one of the host's answers, as the views read it: a field the host leaves out is empty.
pub fn text<'a>(item: &'a Value, field: &str) -> &'a str {
    item[field].as_str().unwrap_or_default()
}

pub fn list<'a>(item: &'a Value, field: &str) -> &'a [Value] {
    item[field].as_array().map_or(&[], Vec::as_slice)
}
