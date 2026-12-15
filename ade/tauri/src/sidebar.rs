//! The sidebar's commands: the list as `ade_core::sidebar` builds it, and the changes its rows make to the index.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

use ade_core::activity::{self, Attention, Entry};
use ade_core::sidebar::{self, Card, Filed, Group, View};
use ade_core::store::{Section, Store};
use serde::Serialize;
use tauri::State;

/// The sessions whose folder was gone at start: the callout names them until they are opened.
pub struct Missing(pub HashSet<String>);

#[derive(Debug, Serialize, specta::Type)]
pub struct Listing {
    pub groups: Vec<Group>,
    /// Callout lines: a session and why it needs a look.
    pub notices: Vec<Notice>,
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
    let notices = sidebar::notices(&store, &HashMap::new(), &missing.0, &HashSet::new());
    Listing { groups: sidebar::groups(&store, &live, &view), notices: notices.into_iter().map(|(id, text)| Notice { id, text }).collect() }
}

/// The activity feed, and through its unread entries the bell.
#[tauri::command]
pub fn activity(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>) -> Vec<Entry> {
    let store = store.lock().unwrap();
    let live = sessions.statuses(store.running());
    let mut waiting = Vec::new();
    for meta in store.sessions().into_iter().filter(|meta| !meta.archived) {
        if live.get(&meta.id) == Some(&sidebar::Status::NeedsYou) {
            waiting.push((meta.id, Attention::NeedsYou));
        } else if meta.unread {
            waiting.push((meta.id, Attention::Finished));
        }
    }
    activity::feed(&store, &waiting)
}

/// Files sessions into `section`, or each keeps its own on none, and in or out of the archive; returns how they were.
#[tauri::command]
pub fn file_sessions(store: State<Mutex<Store>>, ids: Vec<String>, section: Option<Section>, archived: bool) -> Result<Vec<Filed>, String> {
    sidebar::file(&mut store.lock().unwrap(), &ids, section, archived)
}

#[tauri::command]
pub fn restore_sessions(store: State<Mutex<Store>>, filed: Vec<Filed>) -> Result<(), String> {
    sidebar::restore(&mut store.lock().unwrap(), &filed)
}

#[tauri::command]
pub fn set_unread(store: State<Mutex<Store>>, ids: Vec<String>, unread: bool) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    for id in ids {
        let Some(mut meta) = store.session(&id) else { continue };
        meta.unread = unread;
        store.save_session(meta)?;
    }
    Ok(())
}

#[tauri::command]
pub fn drop_session(store: State<Mutex<Store>>, dragged: String, target: String, section: Option<Section>, by_project: bool) -> Result<(), String> {
    sidebar::drop_on(&mut store.lock().unwrap(), &dragged, &target, section, by_project)
}

/// Hides or shows a project under "Hidden projects", or pins it above the others.
#[tauri::command]
pub fn set_project(store: State<Mutex<Store>>, path: String, hidden: Option<bool>, pinned: Option<bool>) -> Result<(), String> {
    store.lock().unwrap().change_settings(None, |settings| {
        for (wanted, list) in [(hidden, &mut settings.hidden_projects), (pinned, &mut settings.pinned_projects)] {
            match wanted {
                Some(true) if !list.contains(&path) => list.push(path.clone()),
                Some(false) => list.retain(|listed| *listed != path),
                _ => {}
            }
        }
    })
}

/// A row's hover card: the branch of its folder and the pull request open from it.
#[tauri::command]
pub async fn session_card(cwd: String) -> Result<Card, String> {
    tauri::async_runtime::spawn_blocking(move || sidebar::card(&PathBuf::from(cwd), "gh")).await.map_err(|error| error.to_string())
}
