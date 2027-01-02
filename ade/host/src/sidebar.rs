//! The sidebar's commands: the list as `ade_core::sidebar` builds it, and the changes its rows make to the index.

pub(crate) mod groups;
pub mod layout;
/// T3 Code's sidebar views: device preferences and each session's sidebar state (`sidebar_views_*`).
pub mod views;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

use crate::shell::{AppHandle, State};
use ade_core::activity::{Entry, Feed};
use ade_core::event::{Event, Record};
use ade_core::sidebar::{self, Card, Filed, Group, Landing, View};
use ade_core::store::tail::Tail;
use ade_core::store::{Section, Store};
use serde::Serialize;

/// The sessions whose folder was gone at start: the callout names them until they are opened.
pub struct Missing(pub HashSet<String>);

#[derive(Debug, Serialize, specta::Type)]
pub struct Listing {
    pub groups: Vec<Group>,
    /// Callout lines: a session and why it needs a look.
    pub notices: Vec<Notice>,
    /// The sessions whose agent waits, between turns, on background work it named.
    pub awaiting: Vec<String>,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct Notice {
    pub id: String,
    pub text: String,
}

#[tauri::command]
pub fn sidebar(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, missing: State<Missing>, view: View) -> Listing {
    let store = store.lock().unwrap();
    let live = sessions.statuses(store.running());
    let steps = sessions.setup_steps.lock().unwrap().clone();
    let notices = sidebar::notices(&store, &steps, &missing.0, &HashSet::new());
    let mut groups = sidebar::groups(&store, &live, &view);
    for row in groups.iter_mut().flat_map(|group| &mut group.rows) {
        if let Some(step) = steps.get(&row.id) {
            row.state.clone_from(step);
        }
    }
    let awaiting = sessions.awaiting(store.running());
    Listing { groups, awaiting, notices: notices.into_iter().map(|(id, text)| Notice { id, text }).collect() }
}

/// The activity feed, and through its unread entries the bell.
#[tauri::command]
pub async fn activity(store: State<'_, Mutex<Store>>, sessions: State<'_, crate::ipc::Sessions>) -> Result<Vec<Entry>, String> {
    let feed = {
        let store = store.lock().unwrap();
        let statuses = sessions.statuses(store.running());
        Feed::capture(&store, &statuses, &sessions.needs(), |id| sessions.activity_summary(id))
    };
    let kept = sessions.activity_logs.clone();
    crate::shell::task::spawn_blocking(move || feed.read(&mut kept.lock().unwrap())).await.map_err(|error| error.to_string())
}

/// Tells the app's windows and the paired devices to read the list again.
pub(crate) fn listed(app: &AppHandle) {
    let _ = app.emit("session-progress", "");
}

/// Each session's `version` now, which a paired device keeps for the change it makes next, maybe offline.
fn versions<'a>(store: &Store, sessions: &crate::ipc::Sessions, ids: impl IntoIterator<Item = &'a String>) -> HashMap<String, String> {
    sidebar::versions(store, &sessions.statuses(store.running()), ids)
}

/// Files sessions into `section`, or each keeps its own on none, and in or out of the archive; returns how they were.
/// `seen` holds each row's `version` as an offline device last read it: a session that changed since is left alone,
/// and missing from the answer.
#[tauri::command]
pub fn file_sessions(
    app: AppHandle,
    store: State<Mutex<Store>>,
    sessions: State<crate::ipc::Sessions>,
    ids: Vec<String>,
    section: Option<Section>,
    archived: bool,
    seen: Option<HashMap<String, String>>,
) -> Result<Vec<Filed>, String> {
    let (root, before) = {
        let mut store = store.lock().unwrap();
        let ids = match seen {
            Some(seen) => sidebar::unchanged(&store, &sessions.statuses(store.running()), ids, &seen),
            None => ids,
        };
        let mut before = sidebar::file(&mut store, &ids, section, archived)?;
        let mut now = versions(&store, &sessions, before.iter().map(|filed| &filed.id));
        for filed in &mut before {
            filed.version = now.remove(&filed.id).unwrap_or_default();
        }
        (store.root.clone(), before)
    };
    if archived || section == Some(Section::Settled) {
        for filed in &before {
            crate::forge::stop_watches(&root, &filed.id);
        }
    }
    listed(&app);
    Ok(before)
}

/// Undoes `file_sessions`; returns each session's `version` after it.
#[tauri::command]
pub fn restore_sessions(app: AppHandle, store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, filed: Vec<Filed>) -> Result<HashMap<String, String>, String> {
    let now = {
        let mut store = store.lock().unwrap();
        sidebar::restore(&mut store, &filed)?;
        versions(&store, &sessions, filed.iter().map(|filed| &filed.id))
    };
    listed(&app);
    Ok(now)
}

#[tauri::command]
pub async fn can_mark_unread(app: AppHandle, id: String) -> Result<bool, String> {
    crate::shell::task::spawn_blocking(move || crate::ipc::Sessions::offers_unread(&app, &id)).await.map_err(|error| error.to_string())
}

/// A second shortcut can arrive before the first change reaches the window.
/// Read and invert the current value under the same lock as the write.
#[tauri::command]
pub fn toggle_thread_read(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, id: String) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let Some(mut meta) = store.session(&id) else { return Ok(()) };
    if !sessions.can_mark_unread(&store, &meta) {
        return Ok(());
    }
    meta.unread = !meta.unread;
    store.save_session(meta)
}

#[tauri::command]
pub fn set_unread(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, ids: Vec<String>, unread: bool) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    for id in ids {
        let Some(mut meta) = store.session(&id) else { continue };
        // A turn may have started since the menu opened. Apply bulk actions only to eligible threads.
        if meta.unread == unread || (unread && !sessions.can_mark_unread(&store, &meta)) {
            continue;
        }
        meta.unread = unread;
        store.save_session(meta)?;
    }
    Ok(())
}

/// Puts `dragged` just above `target`, or with `after` just below it. `from` is the section the row was shown in.
/// Returns its `version` after that.
#[allow(clippy::too_many_arguments, reason = "each is one argument of the page's call")]
#[tauri::command]
pub fn drop_session(
    app: AppHandle,
    store: State<Mutex<Store>>,
    sessions: State<crate::ipc::Sessions>,
    dragged: String,
    target: String,
    section: Option<Section>,
    by_project: bool,
    after: Option<bool>,
    from: Option<Section>,
) -> Result<HashMap<String, String>, String> {
    let (stopped, now) = {
        let mut store = store.lock().unwrap();
        sidebar::drop_on(&mut store, &dragged, &target, Landing { section, by_project, after: after == Some(true), from })?;
        let settled = store.session(&dragged).is_some_and(|session| session.section == Section::Settled);
        (settled.then(|| store.root.clone()), versions(&store, &sessions, [&dragged]))
    };
    if let Some(root) = stopped {
        crate::forge::stop_watches(&root, &dragged);
    }
    listed(&app);
    Ok(now)
}

/// Hides or shows a project under "Hidden projects", or pins it above the others.
#[tauri::command]
pub async fn set_project(store: State<'_, Mutex<Store>>, path: String, hidden: Option<bool>, pinned: Option<bool>) -> Result<(), String> {
    // Look at every session, including those filtered out of the window. Local projects never need host discovery.
    let machines = |store: &Store| {
        store
            .sessions()
            .into_iter()
            .filter(|meta| meta.project() == path)
            .map(|meta| if ade_core::agents::attaches(&meta.command) { ade_core::agents::attach::host(&meta.command).map(str::to_owned) } else { None })
            .collect::<HashSet<_>>()
    };
    let hosts = pinned.map(|_| machines(&store.lock().unwrap())).filter(|hosts| hosts.len() > 1);
    if let Some(hosts) = &hosts {
        let available = crate::cli_sessions::cli_hosts().await?;
        if hosts.iter().flatten().any(|name| !available.iter().any(|(host, online)| host == name && *online)) {
            return Err("Connect every machine for this project before changing its pin.".into());
        }
    }
    let mut store = store.lock().unwrap();
    if hosts.is_some_and(|checked| machines(&store) != checked) {
        return Err("The project's machines changed. Try again.".into());
    }
    store.change_settings(None, |settings| {
        for (wanted, list) in [(hidden, &mut settings.hidden_projects), (pinned, &mut settings.pinned_projects)] {
            match wanted {
                Some(true) if !list.contains(&path) => list.push(path.clone()),
                Some(false) => list.retain(|listed| *listed != path),
                _ => {}
            }
        }
    })
}

/// Check the branch independently so a slow gh never hides the local preview.
#[tauri::command]
pub async fn session_card(cwd: String, branch_only: Option<bool>) -> Result<Card, String> {
    crate::shell::task::spawn_blocking(move || {
        let cwd = PathBuf::from(cwd);
        if branch_only == Some(true) { Card { branch: ade_core::workspace::branch(&cwd), ..Card::default() } } else { sidebar::card(&cwd, "gh") }
    })
    .await
    .map_err(|error| error.to_string())
}

/// The name of the model a session's agent runs, None before the agent has told of any.
#[tauri::command]
pub async fn session_model(app: crate::shell::AppHandle, id: String) -> Result<Option<String>, String> {
    crate::shell::task::spawn_blocking(move || crate::ipc::Sessions::look(&app, &id, &mut Tail::default(), |records, _| model_name(records))).await.map_err(|error| error.to_string())?
}

fn model_name(records: &[Record]) -> Option<String> {
    let options = records.iter().rev().find_map(|record| match &record.event {
        Event::Config { options } => Some(options),
        _ => None,
    })?;
    let model = options.iter().find(|option| option.category == "model" && !option.current.is_empty())?;
    let named = model.choices.iter().find(|choice| choice.value == model.current && !choice.name.is_empty());
    Some(named.map_or(&model.current, |choice| &choice.name).clone())
}
