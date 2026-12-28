//! What several areas ask the host for, each under one key, so that one answer serves them all and `query::invalidate`
//! with the same key asks again. The keys start with the web interface's names.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use ade_core::sidebar::View;
use ade_host::projects::projects as project_entries;
use ade_host::shell::AppHandle;
use ade_host::sidebar::{Listing, views};
use ade_host::window::SessionInfo;
use ade_host::worktrees::ActionsView;
use gpui_kit::{App, Global, Task};

use crate::host;
use crate::query::{self, Held};

pub const SESSIONS: &str = "sessions";
pub const PROJECTS: &str = "projects";
pub const ACTIVITY: &str = "activity";
/// Every listing of the sidebar, whatever its view.
pub const SIDEBAR: &str = "sidebar/";
pub const VIEWS: &str = "sidebar-views";
/// The scripts of a project: `worktree-actions/<project>`.
pub const ACTIONS: &str = "worktree-actions/";

/// Every session that is not archived, side conversations included, the latest first.
pub fn sessions(cx: &mut App) -> Held<Vec<SessionInfo>> {
    query::query(SESSIONS, |app| async move { Ok(ade_host::window::sessions(app).await) }, cx)
}

/// The session `id` as the list has it now.
pub fn session(id: &str, cx: &mut App) -> Option<SessionInfo> {
    sessions(cx).data(cx)?.iter().find(|session| session.id == id).cloned()
}

pub fn sessions_hold(list: &Held<Vec<SessionInfo>>, id: &str, cx: &App) -> bool {
    list.data(cx).is_some_and(|list| list.iter().any(|session| session.id == id))
}

pub fn projects(cx: &mut App) -> Held<Vec<ade_host::projects::ProjectEntry>> {
    query::blocking(PROJECTS, |app: AppHandle| Ok(project_entries(app.state(), None)), cx)
}

pub fn activity(cx: &mut App) -> Held<Vec<ade_core::activity::Entry>> {
    query::query(ACTIVITY, |app: AppHandle| async move { ade_host::sidebar::activity(app.state(), app.state()).await }, cx)
}

/// The sidebar's groups under `view`.
pub fn sidebar(view: View, cx: &mut App) -> Held<Listing> {
    let key = format!("{SIDEBAR}{}", serde_json::to_string(&view).unwrap_or_default());
    query::blocking(key, move |app: AppHandle| Ok(ade_host::sidebar::sidebar(app.state(), app.state(), app.state(), view.clone())), cx)
}

/// The device's preferences of the sidebar and what the index keeps of each session for it.
pub fn views(cx: &mut App) -> Held<views::ViewsState> {
    query::blocking(VIEWS, |app: AppHandle| Ok(views::sidebar_views_state(app.state())), cx)
}

pub fn actions(project: &str, cx: &mut App) -> Held<ActionsView> {
    let of = project.to_string();
    query::query(format!("{ACTIONS}{project}"), move |app| ade_host::worktrees::worktree_actions(app, of.clone()), cx).fresh_for(Duration::from_secs(10), cx)
}

/// Whether the session's folder is on this computer and belongs to a project: scripts, worktrees and Git work there.
pub fn is_local_project(session: &SessionInfo) -> bool {
    !super::navigation::is_scratch(&session.project) && !(session.command.get(1).is_some_and(|arg| arg == "serve") && session.command.iter().any(|arg| arg == "--on"))
}

/// The computer a session's agent runs on, None for this one.
pub fn environment_of(command: &[String]) -> Option<&str> {
    let at = command.iter().position(|arg| arg == "--on" || arg.starts_with("--on="))?;
    let name = command[at].strip_prefix("--on=").or_else(|| command.get(at + 1).map(String::as_str))?;
    (!name.is_empty() && name != LOCAL).then_some(name)
}

const LOCAL: &str = "local";

/// The one computer the sidebar's filter still shows, when it is another one and `project` has a session there.
fn filtered_host(hidden: &[String], sessions: &[SessionInfo], project: &str) -> Option<String> {
    let mut shown: Vec<&str> =
        std::iter::once(LOCAL).chain(sessions.iter().map(|session| environment_of(&session.command).unwrap_or(LOCAL))).filter(|name| !hidden.iter().any(|hidden| hidden == name)).collect();
    shown.sort_unstable();
    shown.dedup();
    let [only] = shown[..] else { return None };
    sessions.iter().any(|session| session.project == project && environment_of(&session.command) == Some(only)).then(|| only.to_string())
}

/// Titles being written now, by session: true while the agent writes one.
#[derive(Default)]
struct Titles(HashMap<String, bool>);

impl Global for Titles {}

/// Whether the agent writes a title for the session now.
pub fn regenerating_title(id: &str, cx: &App) -> bool {
    cx.try_global::<Titles>().is_some_and(|titles| titles.0.get(id) == Some(&true))
}

/// Gives the session a title; None has the agent write one, on this computer with `local`. The window and the sidebar
/// share it, so that one conversation has one title change at a time.
pub fn title_session(session: &SessionInfo, title: Option<String>, local: bool, cx: &mut App) -> Task<Result<(), String>> {
    let id = session.id.clone();
    if cx.default_global::<Titles>().0.contains_key(&id) {
        return Task::ready(Err("A title change is already in progress. Try again when it finishes.".into()));
    }
    cx.default_global::<Titles>().0.insert(id.clone(), title.is_none());
    // The other computer keeps the journal; a name given here would be gone after attaching again.
    let remote = session.remote_host.is_some() && session.command.get(1).is_some_and(|arg| arg == "serve");
    let of = id.clone();
    let writing = host::call(move |app| write_title(app, of, title, remote, local), cx);
    cx.spawn(async move |cx| {
        let written = writing.await;
        cx.update(|cx| {
            cx.default_global::<Titles>().0.remove(&id);
            query::invalidate(SESSIONS, cx);
            query::invalidate(SIDEBAR, cx);
        });
        written
    })
}

async fn write_title(app: AppHandle, id: String, title: Option<String>, remote: bool, local: bool) -> Result<(), String> {
    let command = match title {
        // The agent stores the name and says so with an event.
        None if !local => "/rename-title-ai".to_string(),
        None => {
            let request = serde_json::json!({ "action": "title", "id": id });
            return ade_host::forge::text::text_generation(app, request).await.map(drop);
        }
        Some(title) if !remote => {
            let written = ade_host::shell::task::spawn_blocking(move || ade_host::thread::rename_session(app.state(), id, title));
            return written.await.unwrap_or_else(|error| Err(error.to_string()));
        }
        Some(title) if title.trim().is_empty() || title.contains(['\r', '\n']) => return Err("Enter a title on one line.".into()),
        Some(title) => format!("/rename-title {}", title.trim()),
    };
    ade_host::ipc::session_action(app, id, ade_host::ipc::SessionAction::Command, command).await.map(drop)
}

/// One session starts at a time: a second click waits for the first.
#[derive(Default)]
struct Starting(bool);

impl Global for Starting {}

pub enum Start {
    /// In a project, an empty one for none. Without a command it starts on the computer the sidebar's filter leaves; an
    /// empty command is the default agent on this computer.
    In { project: String, command: Option<Vec<String>> },
    /// In the checkout of this session, on its branch.
    Beside { session: String, branch: String },
}

/// Starts a session and answers its id; None while another one is starting. The unsent drafts are saved first.
pub fn start(what: Start, cx: &mut App) -> Task<Result<Option<String>, String>> {
    if std::mem::replace(&mut cx.default_global::<Starting>().0, true) {
        return Task::ready(Ok(None));
    }
    let saved = super::drafts::flush(cx);
    let list: Vec<SessionInfo> = sessions(cx).data(cx).map(|list| Rc::as_ref(list).clone()).unwrap_or_default();
    cx.spawn(async move |cx| {
        let started = async {
            saved.await?;
            #[cfg(feature = "driver")]
            crate::e2e::START.waits(cx).await;
            cx.update(|cx| host::call(move |app| begin(app, what, list), cx)).await
        }
        .await;
        cx.update(|cx| {
            cx.default_global::<Starting>().0 = false;
            for key in [SIDEBAR, SESSIONS] {
                query::invalidate(key, cx);
            }
        });
        started.map(Some)
    })
}

async fn begin(app: AppHandle, what: Start, list: Vec<SessionInfo>) -> Result<String, String> {
    match what {
        Start::Beside { session, branch } => ade_host::ipc::start_session_on_branch(app, session, branch).await,
        Start::In { project, command } => {
            let command = match command {
                Some(command) => command,
                None => {
                    let prefs = views::sidebar_views_state(app.state()).prefs;
                    let hidden: Vec<String> = serde_json::from_value(prefs["hiddenEnvironments"].clone()).unwrap_or_default();
                    match filtered_host(&hidden, &list, &project) {
                        Some(host) => ade_host::environments::environment_launch(app.state(), app.state(), host)?,
                        None => Vec::new(),
                    }
                }
            };
            ade_host::shell::task::spawn_blocking(move || ade_host::ipc::start_session(app.state(), command, project)).await.unwrap_or_else(|error| Err(error.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::navigation::tests::session;
    use super::*;

    #[test]
    fn a_session_starts_on_the_one_computer_the_filter_leaves_when_the_project_is_there() {
        let mut remote = session("b");
        remote.command = ["agent", "serve", "--on", "studio"].map(String::from).to_vec();
        assert_eq!((environment_of(&remote.command), environment_of(&["agent".into(), "--on=local".into()])), (Some("studio"), None));
        let list = [session("a"), remote];
        assert_eq!(filtered_host(&["local".into()], &list, "/work/app").as_deref(), Some("studio"));
        assert_eq!(filtered_host(&["local".into()], &list, "/work/other"), None);
        assert_eq!(filtered_host(&[], &list, "/work/app"), None);
        assert_eq!(filtered_host(&["studio".into()], &list, "/work/app"), None);
    }
}
