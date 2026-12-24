//! The sidebar's T3 Code views: the device's sidebar preferences and each session's sidebar state, which the page
//! partitions into T3's sections and shelves (`ade/web/src/sidebar-model.ts`). A session keeps what T3 has per thread
//! and ADE's record has no field for (snooze time, settle time, group, tags, auto-settle opt-out) in its `sidebar`
//! extension, which `SessionMeta::extra` carries through every rewrite of the record. Preferences live under
//! `sidebar` in `settings.json`, one key at a time, so keys another build wrote stay.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::worktrees::finish;
use ade_core::agents;
use ade_core::store::{Section, SessionMeta, Store};
use ade_core::workspace;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::{AppHandle, Manager, State};

/// The extension key in a session's index record.
const KEY: &str = "sidebar";
/// The device's preferences, under this key in `settings.json`.
const PREFS: &str = "sidebar";
/// A first-run timestamp, rather than a user preference. Older builds kept it in settings.json.
const AUTO_SETTLE_SINCE: &str = "sidebarAutoSettleSince";
const AUTO_SETTLE_FILE: &str = "sidebar-auto-settle-since.json";
/// The first line of a draft the row shows, in characters.
const PREVIEW: usize = 200;

#[derive(Debug, Serialize, specta::Type)]
pub struct ViewsState {
    /// The device's `sidebar` object, unknown keys too.
    pub prefs: Value,
    pub sessions: Vec<SessionView>,
    /// The folder sessions without a project live under.
    pub scratch: String,
}

#[derive(Debug, Serialize, PartialEq, specta::Type)]
pub struct SessionView {
    pub id: String,
    pub updated: u64,
    /// When the session was made, read from its id; `updated` for an id that does not hold it.
    pub created: u64,
    pub order: Option<i64>,
    pub unread: bool,
    /// The session has a title of its own: it has had a prompt.
    pub titled: bool,
    pub parent: String,
    pub forked_from: String,
    pub side: bool,
    pub draft: bool,
    pub attachments: usize,
    pub links: Vec<(String, u64)>,
    /// The machine an attached session runs on; None on this one.
    pub host: Option<String>,
    /// Filled by the page from `sessions`, which reads the branch.
    pub branch: Option<String>,
    pub preview: String,
    /// The whole unsent draft and its attachments, so a discarded draft can come back with Undo.
    pub draft_text: String,
    pub draft_paths: Vec<String>,
    pub sidebar: Value,
}

/// A session as it was before a change, so one undo puts every changed session back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Previous {
    pub id: String,
    pub section: Section,
    pub archived: bool,
    pub unread: bool,
    pub order: Option<i64>,
    /// The `sidebar` extension as it was; null when the record had none.
    pub sidebar: Value,
    /// How the session was filed right after the change, as `ade_core::sidebar::filed_as` says it.
    #[serde(default)]
    pub after: String,
}

/// When `new_id` made the session: its id starts with the milliseconds in hex.
fn created(id: &str, updated: u64) -> u64 {
    id.get(..11).and_then(|head| u64::from_str_radix(head, 16).ok()).filter(|ms| (1_500_000_000_000..4_000_000_000_000).contains(ms)).unwrap_or(updated)
}

fn view(meta: &SessionMeta) -> SessionView {
    let line = meta.draft.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    SessionView {
        id: meta.id.clone(),
        updated: meta.updated,
        created: created(&meta.id, meta.updated),
        order: meta.order,
        unread: meta.unread,
        titled: !meta.title.is_empty(),
        parent: meta.parent.clone(),
        forked_from: meta.forked_from.clone(),
        side: meta.side,
        draft: !meta.draft.trim().is_empty(),
        attachments: meta.draft_attachments.len(),
        links: meta.links.clone(),
        host: agents::attach::host(&meta.command).filter(|_| agents::attaches(&meta.command)).map(str::to_string),
        branch: None,
        preview: line.chars().take(PREVIEW).collect(),
        draft_text: meta.draft.clone(),
        draft_paths: meta.draft_attachments.clone(),
        sidebar: meta.extra.get(KEY).filter(|value| value.is_object()).cloned().unwrap_or_else(|| Value::Object(Map::new())),
    }
}

pub fn state(store: &Store) -> ViewsState {
    let mut prefs = store.layers("").user.get(PREFS).filter(|value| value.is_object()).cloned().unwrap_or_else(|| Value::Object(Map::new()));
    super::layout::resolve(&mut prefs);
    if prefs.get(AUTO_SETTLE_SINCE).is_none()
        && let Ok(Some(since)) = ade_core::store::read_json::<u64>(&store.root.join(AUTO_SETTLE_FILE))
    {
        prefs[AUTO_SETTLE_SINCE] = since.into();
    }
    let settings = store.settings(None);
    let cards = settings.sidebar_card == ade_core::store::CardStyle::PullRequest;
    if cards || prefs.get("pullRequestCards").is_some() {
        prefs["pullRequestCards"] = cards.into();
    }
    ViewsState {
        prefs,
        sessions: store
            .sessions()
            .iter()
            .filter(|meta| !meta.side || meta.forked_from.is_empty())
            .map(|meta| {
                let mut row = view(meta);
                if let Some(fields) = row.sidebar.as_object_mut() {
                    fields.remove("pullRequestCard");
                }
                if cards && let Some(wake) = meta.wake.as_ref().filter(|wake| wake.number > 0) {
                    row.sidebar["pullRequestCard"] = serde_json::json!({"number":wake.number,"label":wake.label,"branch":wake.branch,"waiting":wake.waiting});
                }
                if let Some(own) = ade_core::agents::known(&crate::ipc::command_of(meta)).and_then(|known| settings.agents.get(known.name))
                    && crate::providers::defaults::valid_accent(&own.accent)
                {
                    row.sidebar["agentAccent"] = Value::String(own.accent.clone());
                }
                row
            })
            .collect(),
        scratch: workspace::scratch_root(&store.root).to_string_lossy().into_owned(),
    }
}

/// Writes one preference under `sidebar` in `settings.json`; null is a value too (auto-settle off).
pub fn set_pref(store: &mut Store, key: &str, value: Value) -> Result<(), String> {
    if key.is_empty() || key.contains(['.', '/']) {
        return Err("Choose a sidebar setting before saving.".into());
    }
    if key == "sidebarRowLayout" {
        return super::layout::write(store, value, false);
    }
    if matches!(key, "defaultSidebarRowLayout" | "defaultSidebarRowLayoutSetAt" | "sidebarRowLayoutSetAt") {
        return Err("Use the sidebar layout editor.".into());
    }
    if key == "pullRequestCards" {
        let enabled = value.as_bool().ok_or("Choose a sidebar card style.")?;
        return store.set_key(None, &["sidebar_card"], Some(Value::from(if enabled { "pull_request" } else { "row" })));
    }
    if key == AUTO_SETTLE_SINCE {
        // The sidebar sends this on mount. A second window can mount before the first
        // request returns. Keep the original start time and leave settings byte-for-byte intact.
        if store.layers("").user.get(PREFS).and_then(|prefs| prefs.get(key)).is_some() {
            return Ok(());
        }
        let path = store.root.join(AUTO_SETTLE_FILE);
        if ade_core::store::read_json::<u64>(&path)?.is_some() {
            return Ok(());
        }
        if value.as_u64().is_none_or(|since| since == 0) {
            return Err("The sidebar start time must be a positive timestamp.".into());
        }
        return ade_core::store::write_json(&path, &value);
    }
    store.set_key(None, &[PREFS, key], Some(value))
}

fn previous(meta: &SessionMeta) -> Previous {
    Previous {
        id: meta.id.clone(),
        section: meta.section,
        archived: meta.archived,
        unread: meta.unread,
        order: meta.order,
        sidebar: meta.extra.get(KEY).cloned().unwrap_or(Value::Null),
        after: String::new(),
    }
}

/// Merges `patch` into the session's `sidebar` extension: a null removes its key.
fn apply(meta: &mut SessionMeta, patch: &Map<String, Value>) {
    if patch.is_empty() {
        return;
    }
    let mut sidebar = match meta.extra.get(KEY) {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    for (key, value) in patch {
        if value.is_null() {
            sidebar.remove(key);
        } else {
            sidebar.insert(key.clone(), value.clone());
        }
    }
    meta.extra.insert(KEY.into(), Value::Object(sidebar));
}

/// Files sessions and merges `patch` into each one's sidebar state; returns how each was, for `restore`.
pub fn update(store: &mut Store, ids: &[String], patch: &Map<String, Value>, section: Option<Section>, archived: Option<bool>, unread: Option<bool>) -> Result<Vec<Previous>, String> {
    if archived == Some(true) {
        ade_core::sidebar::require_idle_children(store, ids)?;
    }
    let mut before = Vec::new();
    for id in ids {
        let Some(mut meta) = store.session(id) else { continue };
        before.push(previous(&meta));
        if let Some(section) = section {
            meta.section = section;
        }
        if let Some(archived) = archived {
            meta.archived = archived;
        }
        if let Some(unread) = unread {
            meta.unread = unread;
        }
        apply(&mut meta, patch);
        if *before.last().expect("pushed above") == previous(&meta) {
            continue;
        }
        store.save_session(meta)?;
    }
    if let Some(archived) = archived {
        for mut child in ade_core::sidebar::side_chats_of(store, ids) {
            if child.archived != archived {
                before.push(previous(&child));
                child.archived = archived;
                store.save_session(child)?;
            }
        }
    }
    for was in &mut before {
        was.after = store.session(&was.id).map(|meta| ade_core::sidebar::filed_as(&meta)).unwrap_or_default();
    }
    Ok(before)
}

/// Puts session `id` in the sidebar's group called `name`, made when there is none; an empty name takes it out.
pub fn join_group(store: &mut Store, id: &str, name: &str) -> Result<(), String> {
    let prefs = store.layers("").user.get(PREFS).cloned().unwrap_or_default();
    if prefs["threadGroupsEnabled"] != true {
        return Err("The user has groups turned off in the sidebar's settings.".into());
    }
    let name = name.trim();
    let mut patch = Map::new();
    if name.is_empty() {
        patch.insert("group".into(), Value::Null);
        patch.insert("groupRemoved".into(), true.into());
    } else {
        let mut groups = prefs["threadGroups"].as_array().cloned().unwrap_or_default();
        let known = groups.iter().find(|group| group["name"].as_str().is_some_and(|known| known.trim().to_lowercase() == name.to_lowercase()));
        let group = match known.and_then(|group| group["id"].as_str()) {
            Some(group) => group.to_string(),
            None => {
                let group = crate::ipc::new_id();
                groups.push(serde_json::json!({ "id": group, "name": name, "icon": null, "color": null, "collapsed": false }));
                set_pref(store, "threadGroups", groups.into())?;
                group
            }
        };
        patch.insert("group".into(), group.into());
        patch.insert("groupRemoved".into(), Value::Null);
    }
    update(store, &[id.to_string()], &patch, None, None, None).map(drop)
}

/// Puts every session back as it was, unless one of them was filed again after the change this undoes.
pub fn restore(store: &mut Store, previous: &[Previous]) -> Result<(), String> {
    ade_core::sidebar::require_undoable(store, previous.iter().map(|was| (was.id.as_str(), was.after.as_str())))?;
    ade_core::sidebar::require_idle_children(store, &previous.iter().filter(|m| m.archived).map(|m| m.id.clone()).collect::<Vec<_>>())?;
    for was in previous {
        let Some(mut meta) = store.session(&was.id) else { continue };
        (meta.section, meta.archived, meta.unread, meta.order) = (was.section, was.archived, was.unread, was.order);
        // An empty object, not a removal: the store keeps an extension the new record leaves out.
        let sidebar = if was.sidebar.is_object() { was.sidebar.clone() } else { Value::Object(Map::new()) };
        meta.extra.insert(KEY.into(), sidebar);
        store.save_session(meta)?;
    }
    Ok(())
}

/// Removes a draft attachment the store copied, and its folder once empty; nothing outside the store's blobs.
fn remove_blob(blobs: &Path, path: &Path) {
    let (Ok(file), Ok(root)) = (ade_core::workspace::canonicalize(path), ade_core::workspace::canonicalize(blobs)) else { return };
    if file == root || !file.starts_with(&root) {
        return;
    }
    if std::fs::remove_file(&file).is_ok()
        && let Some(dir) = file.parent()
        && dir != root
    {
        let _ = std::fs::remove_dir(dir);
    }
}

/// Deletes sessions for good: their index entries, logs and draft attachments. Their folders stay on disk, as a
/// project's or a worktree's files are the user's, and a scratch folder may hold work.
pub fn delete(store: &mut Store, ids: &[String]) -> Result<Vec<String>, String> {
    let blobs = store.blobs();
    let mut deleted = Vec::new();
    let children = ade_core::sidebar::side_chats_of(store, ids);
    // Keep an undeletable child reachable from its parent if the disk fills up.
    for id in children.iter().rev().map(|child| &child.id).chain(ids) {
        let Some(meta) = store.session(id) else { continue };
        store.delete_session(id)?;
        for path in &meta.draft_attachments {
            remove_blob(&blobs, Path::new(path));
        }
        deleted.push(id.clone());
    }
    Ok(deleted)
}

fn is_scratch(store: &Store, meta: &SessionMeta) -> bool {
    Path::new(&meta.project) == workspace::scratch_root(&store.root)
}

/// A live thread can be showing a stale path, so check the saved session again before changing its folder.
fn recover_folder(store: &mut Store, id: &str, expected: &str, replacement: Option<&str>, scratch: bool, project: bool) -> Result<(bool, Vec<String>), String> {
    let meta = store.session(id).ok_or("Session is no longer available.")?;
    if meta.cwd != expected || meta.archived || meta.remote_host().is_some() || !Path::new(expected).is_absolute() {
        return Err("The session or working folder changed. Reopen this session.".into());
    }
    if meta.extra.get("setup_status").and_then(Value::as_str) == Some("preparing") {
        return Err("Wait for worktree setup to finish.".into());
    }
    let missing = match std::fs::metadata(expected) {
        Ok(info) => !info.is_dir(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(error) => return Err(format!("Could not check the session folder: {error}")),
    };
    if replacement.is_none() && !scratch {
        return Ok((!missing, Vec::new()));
    }
    if !missing {
        return Err("The original folder is available again. Check it again before moving.".into());
    }
    if project && (scratch || meta.project() != expected) {
        return Err("Choose a folder for this session only.".into());
    }
    let affected = store.sessions().into_iter().filter(|m| m.id == id || (project && m.cwd == expected && m.project() == expected && m.remote_host().is_none()));
    let mut ids = Vec::new();
    for item in affected {
        if store.running().contains(&item.id) || item.private || crate::ipc::transfer::stored(&item).is_some() || item.extra.get("setup_status").and_then(Value::as_str) == Some("preparing") {
            return Err("A session in this folder is busy, private or transferred. Its folder cannot be changed.".into());
        }
        if agents::attaches(&item.command) && !item.agent_session.is_empty() {
            return Err("This session is managed by a CLI server. Restore its folder before continuing.".into());
        }
        ids.push(item.id);
    }
    let folder = if scratch {
        let root = ade_core::workspace::canonicalize(&store.root).map_err(|e| e.to_string())?;
        let scratch = workspace::scratch_root(&root);
        if root.ancestors().any(|dir| dir.join(".git").exists()) || scratch.join(".git").exists() || scratch.is_symlink() {
            return Err("Cannot start without a project inside a repository or a linked scratch folder.".into());
        }
        std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
        let dir = scratch.join(crate::ipc::new_id());
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        dir.to_string_lossy().into_owned()
    } else {
        let path = replacement.ok_or("Choose a folder.")?;
        if !Path::new(path).is_absolute() || !Path::new(path).is_dir() {
            return Err("Choose an existing folder.".into());
        }
        path.to_owned()
    };
    if let Err(error) = store.recover_folders(&ids, expected, &folder, project, scratch) {
        if scratch {
            let _ = std::fs::remove_dir(&folder);
        }
        return Err(error);
    }
    Ok((true, ids))
}

#[tauri::command]
pub fn sidebar_views_recover_folder(
    store: State<Mutex<Store>>,
    sessions: State<crate::ipc::Sessions>,
    id: String,
    expected: String,
    replacement: Option<String>,
    scratch: Option<bool>,
    project: Option<bool>,
) -> Result<bool, String> {
    let mut store = store.lock().unwrap();
    let (found, ids) = recover_folder(&mut store, &id, &expected, replacement.as_deref(), scratch.unwrap_or_default(), project.unwrap_or_default())?;
    for key in ids {
        sessions.forget(&key);
    }
    Ok(found)
}

/// Moves an idle session to project folder `project`: the next turn runs there with the whole history. Its files do
/// not move. A session on another machine, or in a worktree made for another repository, stays where it is.
pub fn move_to(store: &mut Store, id: &str, project: &str) -> Result<(), String> {
    let folder = Path::new(project.trim());
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(format!("{} is not a folder's full path", folder.display()));
    }
    let Some(mut meta) = store.session(id) else { return Err(format!("No session {id}. Nothing was moved.")) };
    if store.running().contains(id) {
        return Err("A turn runs in this session. Move it when the turn ends.".into());
    }
    if agents::attach::host(&meta.command).is_some() {
        return Err("This session runs on another machine. Continue it there instead.".into());
    }
    let target = folder.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
    let worktree = !meta.project.is_empty() && meta.project != meta.cwd && !is_scratch(store, &meta);
    if worktree && meta.project != target {
        return Err(format!("This session works in a worktree of {}. Its branch and changes would not follow it to {target}.", meta.project));
    }
    if meta.cwd == target && meta.project.is_empty() {
        return Ok(());
    }
    (meta.cwd, meta.project) = (target, String::new());
    store.save_session(meta)
}

/// What turning a scratch session into a project needs: its folder, once checked.
fn promotable(store: &Store, id: &str) -> Result<PathBuf, String> {
    let meta = store.session(id).ok_or_else(|| format!("No session {id}."))?;
    if !is_scratch(store, &meta) {
        return Err("Only a session without a project can become a project.".into());
    }
    if store.running().contains(id) {
        return Err("A turn runs in this session. Turn it into a project when the turn ends.".into());
    }
    let folder = PathBuf::from(&meta.cwd);
    if !folder.is_dir() {
        return Err(format!("{} is missing.", folder.display()));
    }
    Ok(folder)
}

/// Lists the scratch folder as a project of its own, and moves every session in it there with its history.
pub fn adopt(store: &mut Store, folder: &Path) -> Result<String, String> {
    let path = folder.to_string_lossy().into_owned();
    ade_core::projects::add(store, &path)?;
    let scratch = workspace::scratch_root(&store.root);
    for mut meta in store.sessions().into_iter().filter(|meta| meta.cwd == path && Path::new(&meta.project) == scratch) {
        meta.project.clear();
        store.save_session(meta)?;
    }
    Ok(path)
}

/// Adds files the store keeps to the session's unsent draft, as a drop on its row does.
pub fn attach(store: &mut Store, id: &str, paths: &[String]) -> Result<(), String> {
    let Some(mut meta) = store.session(id) else { return Err(format!("No session {id}.")) };
    if meta.archived {
        return Err("This session is archived and read-only. Unarchive it to add files.".into());
    }
    for path in paths {
        if !meta.draft_attachments.contains(path) {
            meta.draft_attachments.push(path.clone());
        }
    }
    crate::ipc::validate_attachments(store, &meta.draft_attachments)?;
    store.save_session(meta)
}

/// Resolve only local folders, outside the store lock. A path from another
/// machine is never opened here, even when it also exists on this machine.
#[tauri::command]
pub async fn sidebar_repositories(store: State<'_, Mutex<Store>>) -> Result<Value, String> {
    let (root, sessions) = {
        let store = store.lock().unwrap();
        (store.root.clone(), store.sessions())
    };
    tauri::async_runtime::spawn_blocking(move || repository_hints(&root, &sessions)).await.map_err(|error| error.to_string())
}

fn repository_hints(root: &Path, sessions: &[SessionMeta]) -> Value {
    let mut hints = Map::new();
    let (remote, local): (Vec<_>, Vec<_>) = sessions.iter().filter(|s| !s.private).partition(|s| s.remote_host().is_some());
    for session in remote {
        if let Some(identity) = session.extra.get("remote_repository") {
            hints.insert(session.id.clone(), identity.clone());
        }
    }
    let folders: Vec<&str> = local.iter().map(|session| session.project()).collect();
    let found = repositories(root, &folders);
    for session in local {
        if let Some((key, relative)) = found.get(session.project()) {
            hints.insert(session.id.clone(), serde_json::json!({"key": key, "relative": relative}));
        }
    }
    Value::Object(hints)
}

/// The repository of each of `folders` that is in one with a known remote: the remote's key, the same for every
/// checkout of it, and the folder's place in the checkout.
pub(crate) fn repositories(root: &Path, folders: &[&str]) -> std::collections::HashMap<String, (String, String)> {
    use crate::onboarding::scan;
    use std::collections::HashMap;
    let of: HashMap<&str, &Path> = folders
        .iter()
        .filter(|folder| Path::new(folder).is_absolute() && !Path::new(folder).starts_with(root))
        .filter_map(|folder| Some((*folder, Path::new(*folder).ancestors().find(|p| p.join(".git").exists())?)))
        .collect();
    let roots: Vec<_> = of.values().map(|p| p.to_path_buf()).collect();
    let exclusions = scan::Exclusions::new(root.parent().unwrap_or(root), &std::env::temp_dir(), root);
    let projects = scan::resolve_projects(&roots, &exclusions);
    let known = |folder: &str, repo: &Path| {
        let git = projects.get(repo)?.as_ref()?.git.as_ref()?;
        git.repository.as_ref()?;
        let relative = Path::new(folder).strip_prefix(repo).ok()?;
        Some((folder.to_string(), (git.remote_key.clone()?, relative.to_string_lossy().replace('\\', "/"))))
    };
    of.iter().filter_map(|(folder, repo)| known(folder, repo)).collect()
}

#[tauri::command]
pub fn sidebar_views_state(store: State<Mutex<Store>>) -> ViewsState {
    state(&store.lock().unwrap())
}

#[tauri::command]
pub fn sidebar_views_set_pref(store: State<Mutex<Store>>, key: String, value: Value) -> Result<(), String> {
    set_pref(&mut store.lock().unwrap(), &key, value)
}

/// Files sessions into `section`, in or out of the archive, read or unread, and merges `patch` into their sidebar
/// state; returns how they were. Settling or archiving stops their pull request watches, as `file_sessions` does.
#[tauri::command]
pub fn sidebar_views_update(
    app: AppHandle,
    store: State<Mutex<Store>>,
    ids: Vec<String>,
    patch: Map<String, Value>,
    section: Option<Section>,
    archived: Option<bool>,
    unread: Option<bool>,
) -> Result<Vec<Previous>, String> {
    let (root, before) = {
        let mut store = store.lock().unwrap();
        let before = update(&mut store, &ids, &patch, section, archived, unread)?;
        (store.root.clone(), before)
    };
    if archived == Some(true) || section == Some(Section::Settled) {
        for was in &before {
            crate::forge::stop_watches(&root, &was.id);
        }
    }
    super::listed(&app);
    Ok(before)
}

#[tauri::command]
pub fn sidebar_views_restore(app: AppHandle, store: State<Mutex<Store>>, previous: Vec<Previous>) -> Result<(), String> {
    restore(&mut store.lock().unwrap(), &previous)?;
    super::listed(&app);
    Ok(())
}

#[tauri::command]
pub async fn sidebar_views_delete_preview(app: AppHandle, ids: Vec<String>) -> Result<Vec<finish::Removal>, String> {
    finish::preview(app, ids).await
}

/// A timed draft discard and legacy clients send no worktree confirmation.
/// Those requests only remove the record, never the user's files.
#[tauri::command]
pub async fn sidebar_views_delete(app: AppHandle, ids: Vec<String>, confirmed: Option<Vec<finish::Removal>>) -> Result<Vec<String>, String> {
    if let Some(confirmed) = confirmed {
        finish::remove_selected(app.clone(), &ids, confirmed).await?;
    } else if finish::preview(app.clone(), ids.clone()).await?.iter().any(finish::Removal::has_local_changes) {
        return Err("Worktree changes found. Review the files before deleting this thread.".into());
    }
    let state = app.state::<Mutex<Store>>();
    let sessions = app.state::<crate::ipc::Sessions>();
    let mut store = state.lock().unwrap();
    ade_core::sidebar::require_idle_children(&store, &ids)?;
    let children = ade_core::sidebar::side_chats_of(&store, &ids);
    for id in ids.iter().chain(children.iter().map(|child| &child.id)) {
        sessions.forget(id);
        store.set_running(id, false);
    }
    delete(&mut store, &ids)
}

/// Moves an idle session to another project; its agent starts there with the next prompt.
#[tauri::command]
pub fn sidebar_views_move(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, id: String, project: String) -> Result<(), String> {
    move_to(&mut store.lock().unwrap(), &id, &project)?;
    sessions.forget(&id);
    Ok(())
}

/// Turns a scratch session's folder into a project: a git repository, listed under its own name, as ADE's native
/// sidebar does. T3 Code promotes without `git init`; ADE keeps its own, so the folder shows as a repository at once.
#[tauri::command]
pub async fn sidebar_views_turn_into_project(store: State<'_, Mutex<Store>>, id: String) -> Result<String, String> {
    let folder = promotable(&store.lock().unwrap(), &id)?;
    if !folder.join(".git").exists() {
        let dir = folder.clone();
        tauri::async_runtime::spawn_blocking(move || workspace::git(&dir, &["init", "--quiet"])).await.map_err(|error| error.to_string())??;
    }
    adopt(&mut store.lock().unwrap(), &folder)
}

#[tauri::command]
pub fn sidebar_views_attach(store: State<Mutex<Store>>, id: String, paths: Vec<String>) -> Result<(), String> {
    attach(&mut store.lock().unwrap(), &id, &paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(store: &mut Store, id: &str, cwd: &str) -> SessionMeta {
        let meta = SessionMeta { id: id.into(), cwd: cwd.into(), updated: 1, ..SessionMeta::default() };
        store.save_session(meta.clone()).unwrap();
        meta
    }

    fn patch(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn sidebar_repository_metadata_is_scoped_to_its_host() {
        let home = tempfile::tempdir().unwrap();
        let repo = home.path().join("repo");
        let cwd = repo.join("app");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join(".git/config"), "[remote \"origin\"]\n url = https://user:pass@example.org/Team/Repo.git").unwrap();
        let local = SessionMeta { id: "local".into(), cwd: cwd.to_string_lossy().into_owned(), ..Default::default() };
        let mut remote = local.clone();
        remote.id = "host".into();
        remote.command = agents::attach::on_host(&crate::cli_sessions::default_command(), Some("studio"));
        let root = home.path().join(".agents");
        let hints = repository_hints(&root, &[local, remote.clone()]);
        assert_eq!(hints, json!({"local":{"key":"example.org/team/repo","relative":"app"}}));
        remote.extra.insert("remote_repository".into(), hints["local"].clone());
        assert_eq!(repository_hints(&root, &[remote.clone()])["host"], hints["local"]);
        remote.private = true;
        assert_eq!(repository_hints(&root, &[remote]), json!({}));
    }

    #[test]
    fn pull_request_cards_follow_the_existing_device_style_and_only_expose_display_fields() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let mut meta = session(&mut store, "watch", "/repo");
        meta.wake = Some(ade_core::wake::Wake { number: 44, label: "repo#44".into(), branch: "topic".into(), waiting: "checks".into(), head: "private".into(), ..Default::default() });
        store.save_session(meta).unwrap();
        assert!(state(&store).sessions[0].sidebar.get("pullRequestCard").is_none());
        set_pref(&mut store, "pullRequestCards", json!(true)).unwrap();
        let restored = Store::open(dir.path()).unwrap();
        assert_eq!(state(&restored).sessions[0].sidebar["pullRequestCard"], json!({"number":44,"label":"repo#44","branch":"topic","waiting":"checks"}));
        set_pref(&mut store, "pullRequestCards", json!(false)).unwrap();
        assert!(state(&store).sessions[0].sidebar.get("pullRequestCard").is_none());
    }

    #[test]
    fn a_side_chat_is_listed_only_under_its_parent_but_a_fork_stays_in_the_sidebar() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        session(&mut store, "parent", "/tmp");
        for (id, side) in [("child", true), ("fork", false)] {
            let mut item = session(&mut store, id, "/tmp");
            item.forked_from = "parent".into();
            item.side = side;
            store.save_session(item).unwrap();
        }
        let mut ids: Vec<_> = state(&store).sessions.into_iter().map(|session| session.id).collect();
        ids.sort();
        assert_eq!(ids, ["fork", "parent"]);
        assert!(store.session("child").is_some());
    }

    #[test]
    fn archive_and_delete_include_the_side_chat_but_not_its_siblings_or_forks() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        session(&mut store, "parent", "/tmp");
        session(&mut store, "other", "/tmp");
        for (id, parent, side) in [("child", "parent", true), ("other-child", "other", true), ("fork", "parent", false)] {
            let mut item = session(&mut store, id, "/tmp");
            item.forked_from = parent.into();
            item.side = side;
            store.save_session(item).unwrap();
        }
        let ids = ["parent".into()];
        let undo = update(&mut store, &ids, &patch(json!({})), None, Some(true), None).unwrap();
        assert!(store.session("child").unwrap().archived);
        assert!(!store.session("fork").unwrap().archived);
        restore(&mut store, &undo).unwrap();
        assert!(!store.session("child").unwrap().archived);
        delete(&mut store, &ids).unwrap();
        assert!(store.session("parent").is_none());
        assert!(store.session("child").is_none());
        assert!(store.session("fork").is_some());
        assert!(store.session("other-child").is_some());
    }

    #[test]
    fn a_snooze_keeps_its_time_and_one_undo_puts_back_every_session_as_it_was() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let mut a = session(&mut store, "a", "/tmp");
        a.extra.insert("newer".into(), json!({"kept": true}));
        a.order = Some(-5);
        store.save_session(a).unwrap();
        session(&mut store, "b", "/tmp");
        let ids = vec!["a".to_string(), "b".to_string()];
        let until = json!("2026-12-21T09:00:00.000Z");
        let before = update(&mut store, &ids, &patch(json!({"snoozedUntil": until, "snoozedAt": "2026-12-20T10:00:00.000Z"})), Some(Section::Snoozed), None, None).unwrap();
        let a = store.session("a").unwrap();
        assert_eq!(a.section, Section::Snoozed);
        assert_eq!(a.extra[KEY]["snoozedUntil"], until);
        assert_eq!(a.extra["newer"], json!({"kept": true}), "an extension another build wrote stays");
        restore(&mut store, &before).unwrap();
        let reopened = Store::open(home.path()).unwrap();
        for id in ["a", "b"] {
            let meta = reopened.session(id).unwrap();
            assert_eq!(meta.section, Section::Active);
            assert_eq!(meta.extra[KEY], json!({}));
        }
        assert_eq!(reopened.session("a").unwrap().order, Some(-5));
        assert_eq!(reopened.session("a").unwrap().extra["newer"], json!({"kept": true}));
    }

    #[test]
    fn an_undo_after_another_device_filed_the_session_does_nothing() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        session(&mut store, "a", "/tmp");
        session(&mut store, "b", "/tmp");
        let ids = ["a".to_string(), "b".to_string()];
        let settled = json!({"settledAt": "2026-12-22T10:00:00Z"});
        let before = update(&mut store, &ids, &patch(settled.clone()), Some(Section::Settled), None, None).unwrap();
        ade_core::sidebar::file(&mut store, &ids[1..], Some(Section::Pinned), false).unwrap();
        assert!(restore(&mut store, &before).unwrap_err().contains("changed since"));
        assert_eq!((store.session("a").unwrap().section, &store.session("a").unwrap().extra[KEY]), (Section::Settled, &settled), "all or nothing");
        assert_eq!(store.session("b").unwrap().section, Section::Pinned);
    }

    #[test]
    fn a_session_joins_a_group_by_name_and_leaves_it() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(folder.path()).unwrap();
        let id = session(&mut store, "a", "/work").id;
        assert!(join_group(&mut store, &id, "Release").unwrap_err().contains("turned off"));
        set_pref(&mut store, "threadGroupsEnabled", true.into()).unwrap();
        join_group(&mut store, &id, "Release").unwrap();
        join_group(&mut store, &id, " release ").unwrap();
        let shown = state(&store);
        assert_eq!(shown.prefs["threadGroups"].as_array().unwrap().len(), 1, "found by its name, not made again");
        assert_eq!(shown.sessions[0].sidebar["group"], shown.prefs["threadGroups"][0]["id"]);
        join_group(&mut store, &id, "").unwrap();
        assert!(state(&store).sessions[0].sidebar.get("group").is_none());
    }

    #[test]
    fn a_null_in_the_patch_removes_its_key_and_a_change_to_nothing_writes_no_record() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        session(&mut store, "a", "/tmp");
        let ids = vec!["a".to_string()];
        update(&mut store, &ids, &patch(json!({"group": "g1", "tags": ["wip"]})), None, None, None).unwrap();
        update(&mut store, &ids, &patch(json!({"group": null})), None, None, None).unwrap();
        assert_eq!(store.session("a").unwrap().extra[KEY], json!({"tags": ["wip"]}));
        let index = std::fs::metadata(home.path().join("index.log")).unwrap().len();
        update(&mut store, &ids, &patch(json!({"tags": ["wip"]})), Some(Section::Active), Some(false), None).unwrap();
        assert_eq!(std::fs::metadata(home.path().join("index.log")).unwrap().len(), index);
    }

    #[test]
    fn marking_the_first_run_never_rewrites_older_settings_or_moves_the_start_time() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("settings.json");
        let original = r#"{ "hibernate_minutes": 120, "sidebar": { "future": true } }"#;
        std::fs::write(&path, original).unwrap();
        let mut store = Store::open(home.path()).unwrap();
        assert!(set_pref(&mut store, AUTO_SETTLE_SINCE, json!(-10)).is_err());
        set_pref(&mut store, AUTO_SETTLE_SINCE, json!(1000)).unwrap();
        set_pref(&mut store, AUTO_SETTLE_SINCE, json!(2000)).unwrap();
        drop(store);
        let store = Store::open(home.path()).unwrap();
        assert_eq!(state(&store).prefs, json!({"future": true, "sidebarAutoSettleSince": 1000}));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn an_existing_settle_time_wins_and_an_unknown_marker_is_never_replaced() {
        let home = tempfile::tempdir().unwrap();
        let marker = home.path().join(AUTO_SETTLE_FILE);
        std::fs::write(&marker, r#"{"version":2}"#).unwrap();
        let mut store = Store::open(home.path()).unwrap();
        assert!(set_pref(&mut store, AUTO_SETTLE_SINCE, json!(2000)).is_err());
        assert!(!home.path().join("settings.json").exists());
        drop(store);
        let original = r#"{"sidebar":{"sidebarAutoSettleSince":500}}"#;
        let path = home.path().join("settings.json");
        std::fs::write(&path, original).unwrap();
        let mut store = Store::open(home.path()).unwrap();
        set_pref(&mut store, AUTO_SETTLE_SINCE, json!(3000)).unwrap();
        assert_eq!(state(&store).prefs[AUTO_SETTLE_SINCE], 500);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), r#"{"version":2}"#);
    }

    #[test]
    fn preferences_go_under_sidebar_one_key_at_a_time_and_keep_keys_this_build_does_not_know() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("settings.json"), r#"{"sidebar":{"futureKey":[1,2]},"keep_awake":false}"#).unwrap();
        let mut store = Store::open(home.path()).unwrap();
        set_pref(&mut store, "sidebarWorkingShelfEnabled", json!(false)).unwrap();
        set_pref(&mut store, "sidebarAutoSettleAfterDays", Value::Null).unwrap();
        assert!(set_pref(&mut store, "a.b", json!(1)).is_err());
        let file: Value = serde_json::from_str(&std::fs::read_to_string(home.path().join("settings.json")).unwrap()).unwrap();
        assert_eq!(file["sidebar"], json!({"futureKey": [1, 2], "sidebarWorkingShelfEnabled": false, "sidebarAutoSettleAfterDays": null}));
        assert_eq!(file["keep_awake"], json!(false));
        assert_eq!(state(&store).prefs["futureKey"], json!([1, 2]));
    }

    #[test]
    fn the_state_reads_the_draft_line_the_machine_and_the_time_the_id_holds() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let made = 1_766_000_000_000u64;
        let id = format!("{made:x}1a2b0");
        let meta = SessionMeta {
            id: id.clone(),
            cwd: "/tmp".into(),
            updated: made + 5,
            draft: "\n  fix the build  \nmore".into(),
            command: vec!["agent".into(), "serve".into(), "--on".into(), "studio".into()],
            ..SessionMeta::default()
        };
        store.save_session(meta).unwrap();
        let view = state(&store).sessions.into_iter().find(|view| view.id == id).unwrap();
        assert_eq!((view.created, view.preview.as_str(), view.host.as_deref(), view.draft), (made, "fix the build", Some("studio"), true));
        assert_eq!(created("not-hex", 7), 7);
    }

    #[test]
    fn delete_removes_the_record_and_the_draft_attachments_but_leaves_the_folder() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let folder = home.path().join("work");
        std::fs::create_dir_all(&folder).unwrap();
        let blob_dir = store.blobs().join("x1");
        std::fs::create_dir_all(&blob_dir).unwrap();
        let blob = blob_dir.join("note.txt");
        std::fs::write(&blob, "hi").unwrap();
        let outside = home.path().join("mine.txt");
        std::fs::write(&outside, "keep").unwrap();
        let mut meta = session(&mut store, "a", &folder.to_string_lossy());
        meta.draft_attachments = vec![blob.to_string_lossy().into_owned(), outside.to_string_lossy().into_owned()];
        store.save_session(meta).unwrap();
        assert_eq!(delete(&mut store, &["a".to_string(), "gone".to_string()]).unwrap(), vec!["a".to_string()]);
        assert!(store.session("a").is_none());
        assert!(!blob.exists() && !blob_dir.exists());
        assert!(outside.exists(), "a file outside the store's blobs is never removed");
        assert!(folder.is_dir());
    }

    #[test]
    fn only_a_missing_folder_can_be_replaced_and_the_session_survives() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let old = home.path().join("gone");
        let cwd = old.to_string_lossy();
        let folder = home.path().to_string_lossy();
        session(&mut store, "saved", &cwd);
        assert!(!recover_folder(&mut store, "saved", &cwd, None, false, false).unwrap().0);
        assert!(recover_folder(&mut store, "saved", &cwd, Some("relative"), false, false).is_err());
        std::fs::create_dir(&old).unwrap();
        assert!(recover_folder(&mut store, "saved", &cwd, None, false, false).unwrap().0);
        assert!(recover_folder(&mut store, "saved", &cwd, Some(&folder), false, false).is_err());
        std::fs::remove_dir(&old).unwrap();
        assert!(recover_folder(&mut store, "saved", &cwd, Some(&folder), false, false).unwrap().0);
        assert_eq!(store.session("saved").unwrap().cwd, folder);
        assert!(recover_folder(&mut store, "saved", &cwd, Some(&folder), false, false).is_err());
    }

    #[test]
    fn missing_project_recovery_validates_every_thread_before_changing_any() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let old = home.path().join("gone").to_string_lossy().into_owned();
        let target = home.path().to_string_lossy();
        ade_core::projects::add(&mut store, &old).unwrap();
        session(&mut store, "one", &old);
        session(&mut store, "two", &old);
        store.set_running("two", true);
        assert!(recover_folder(&mut store, "one", &old, Some(&target), false, true).is_err());
        assert_eq!(store.session("one").unwrap().cwd, old);
        store.set_running("two", false);
        assert_eq!(recover_folder(&mut store, "one", &old, Some(&target), false, true).unwrap().1.len(), 2);
        drop(store);
        let store = Store::open(home.path()).unwrap();
        assert_eq!(store.session("one").unwrap().cwd, target.as_ref());
        assert_eq!(store.session("two").unwrap().cwd, target.as_ref());
        assert!(store.project(&target).is_some());
        assert!(store.project(&old).is_none());
    }

    #[test]
    fn a_move_refuses_a_running_session_a_remote_one_and_a_worktree_of_another_repository() {
        let home = tempfile::tempdir().unwrap();
        // A running turn would otherwise hold the test machine awake.
        std::fs::write(home.path().join("settings.json"), r#"{"keep_awake":false}"#).unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let (repo, other) = (home.path().join("repo"), home.path().join("other"));
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let other_path = other.to_string_lossy().into_owned();
        session(&mut store, "plain", &repo.to_string_lossy());
        move_to(&mut store, "plain", &other_path).unwrap();
        assert_eq!(store.session("plain").unwrap().cwd, other_path);
        let mut tree = session(&mut store, "tree", &home.path().join("worktree").to_string_lossy());
        tree.project = repo.to_string_lossy().into_owned();
        store.save_session(tree).unwrap();
        assert!(move_to(&mut store, "tree", &other_path).unwrap_err().contains("worktree"));
        let mut remote = session(&mut store, "remote", &repo.to_string_lossy());
        remote.command = vec!["agent".into(), "serve".into(), "--on".into(), "studio".into()];
        store.save_session(remote).unwrap();
        assert!(move_to(&mut store, "remote", &other_path).unwrap_err().contains("another machine"));
        store.set_running("plain", true);
        assert!(move_to(&mut store, "plain", &repo.to_string_lossy()).unwrap_err().contains("turn"));
        store.set_running("plain", false);
        assert!(move_to(&mut store, "plain", "relative/path").is_err());
    }

    #[test]
    fn a_scratch_folder_becomes_a_project_and_takes_its_sessions_along() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let scratch = workspace::scratch_root(&store.root);
        let folder = scratch.join("s1");
        std::fs::create_dir_all(&folder).unwrap();
        let mut meta = session(&mut store, "s1", &folder.to_string_lossy());
        meta.project = scratch.to_string_lossy().into_owned();
        store.save_session(meta).unwrap();
        session(&mut store, "elsewhere", "/tmp");
        assert_eq!(promotable(&store, "s1").unwrap(), folder);
        assert!(promotable(&store, "elsewhere").is_err());
        let path = adopt(&mut store, &folder).unwrap();
        assert!(store.project(&path).is_some());
        assert_eq!(store.session("s1").unwrap().project, "");
        assert_eq!(store.session("s1").unwrap().cwd, path);
    }

    #[test]
    fn a_drop_adds_only_files_the_store_keeps_and_never_to_an_archived_session() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let dir = store.blobs().join("y1");
        std::fs::create_dir_all(&dir).unwrap();
        let blob = dir.join("a.png");
        std::fs::write(&blob, [0u8]).unwrap();
        let blob = blob.to_string_lossy().into_owned();
        session(&mut store, "a", "/tmp");
        attach(&mut store, "a", std::slice::from_ref(&blob)).unwrap();
        attach(&mut store, "a", std::slice::from_ref(&blob)).unwrap();
        assert_eq!(store.session("a").unwrap().draft_attachments, vec![blob.clone()]);
        assert!(attach(&mut store, "a", &[home.path().join("x").to_string_lossy().into_owned()]).is_err());
        let mut archived = store.session("a").unwrap();
        archived.archived = true;
        store.save_session(archived).unwrap();
        assert!(attach(&mut store, "a", &[blob]).unwrap_err().contains("read-only"));
    }
}

#[cfg(test)]
mod bindings {
    use super::*;

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/sidebar-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn sidebar_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(specta::Types::default().register::<ViewsState>().register::<SessionView>().register::<Previous>());
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/sidebar/views.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
            "ade/web/src/sidebar-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it"
        );
    }
}
