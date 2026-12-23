//! CLI discovery stays on the selected host. The window stores a reference and its own UI state.
//! Only 'agent connect' reads the CLI index and decides which hosts belong to this user.

use std::path::Path;
use std::sync::Mutex;

use ade_core::agents::{self, attach};
use ade_core::store::{self, SessionMeta, Store};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Default, Deserialize, Serialize, specta::Type)]
pub struct CliSession {
    pub session: String,
    pub title: String,
    pub cwd: String,
    pub running: bool,
    pub busy: bool,
    #[serde(default, skip_serializing)]
    #[specta(skip)]
    started_by: String,
    /// The starter when it is on another computer than the session; older CLIs leave it out.
    #[serde(default, skip_serializing)]
    #[specta(skip)]
    starter: Option<Starter>,
    #[serde(default, skip_serializing)]
    #[specta(skip)]
    repository: Option<serde_json::Value>,
    #[serde(default)]
    pub private: bool,
    /// Older hosts omit these fields. Never infer that a live session has been saved.
    pub saved: Option<bool>,
    pub updated: Option<u64>,
    pub turns: Option<u64>,
    pub pid: Option<u32>,
    #[serde(skip_deserializing)]
    pub current: bool,
    #[serde(skip_deserializing)]
    pub same_workspace: bool,
    #[serde(skip_serializing_if = "Option::is_none", skip_deserializing)]
    pub transfer: Option<ade_core::event::ThreadTransfer>,
}

#[derive(Debug, Deserialize)]
struct Starter {
    /// `local` for this computer, as the CLI names it.
    host: String,
    session: String,
}

pub fn default_command() -> Vec<String> {
    vec!["agent".into(), "serve".into()]
}

fn connect(arguments: &[&str], operation: &str) -> Result<Vec<u8>, String> {
    let output = attach::isolated("agent")
        .arg("connect")
        .args(arguments)
        .output()
        .map_err(|error| format!("Cannot run Agent CLI ({error}). Install agent on PATH, then refresh. Your sessions have not changed."))?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Agent CLI could not {operation} ({}). {} Check the host and CLI version, then refresh.", output.status, ade_core::log::redact(reason.trim())));
    }
    Ok(output.stdout)
}

/// Host discovery can contact Tailscale. Never run it to list local sessions.
#[tauri::command]
pub async fn cli_hosts() -> Result<Vec<(String, bool)>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let bytes = connect(&["--hosts"], "list hosts")?;
        Ok(String::from_utf8_lossy(&bytes).lines().filter_map(|line| line.split_once(' ')).map(|(name, state)| (name.to_owned(), state == "online")).collect())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn rows(bytes: &[u8], host: Option<&str>, source: Option<&SessionMeta>) -> Result<Vec<CliSession>, String> {
    const INVALID: &str = "Agent CLI did not return a session list. Update Agent CLI, then refresh.";
    let raw: Vec<serde_json::Value> = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    let mut rows: Vec<CliSession> = Vec::with_capacity(raw.len());
    let source = source.filter(|meta| agents::attaches(&meta.command) && attach::host(&meta.command) == host);
    for value in raw {
        let transfer = ade_core::event::ThreadTransfer::from_status(&value);
        let mut row: CliSession = serde_json::from_value(value).map_err(|_| INVALID)?;
        if !row.private && transfer.active() {
            row.transfer = Some(transfer);
        }
        row.current = source.is_some_and(|meta| meta.agent_session == row.session);
        // Compare host paths exactly like the CLI. Never walk or canonicalize a remote path here.
        row.same_workspace = source.is_some_and(|meta| {
            let cwd = if host.is_some() { meta.remote_cwd() } else { Some(meta.cwd.as_str()) };
            cwd == Some(row.cwd.as_str())
        });
        if row.private {
            row.title = "Private session".into();
            row.saved = Some(false);
            row.turns = None;
            row.updated = None;
        }
        // A corrupt host timestamp cannot be rendered as an ECMAScript date.
        row.updated = row.updated.filter(|ms| (1..=8_640_000_000_000_000).contains(ms));
        if !row.running || row.pid.is_some_and(|pid| pid < 2) {
            row.pid = None;
        }
        rows.push(row);
    }
    Ok(rows)
}

async fn discover(host: Option<String>, source: Option<SessionMeta>) -> Result<Vec<CliSession>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = match &host {
            Some(host) if host.is_empty() || host.starts_with('-') || host == "local" || host == "auto" || host.contains(char::is_control) => return Err("Choose a remote host from the list.".into()),
            Some(host) => connect(&["--sessions", "--on", host], "list sessions")?,
            None => connect(&["--sessions"], "list sessions")?,
        };
        rows(&bytes, host.as_deref(), source.as_ref())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn cli_sessions(store: State<'_, Mutex<Store>>, host: Option<String>, source: Option<String>) -> Result<Vec<CliSession>, String> {
    let current = source.as_deref().map(|id| store.lock().unwrap().session(id).ok_or("The current conversation is closed. Reopen it and try again.")).transpose()?;
    discover(host, current).await
}

fn valid_session(session: &str) -> bool {
    !session.is_empty() && !session.starts_with('-') && session.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn can_stop(rows: &[CliSession], session: &str, server: u32) -> bool {
    server > 1 && valid_session(session) && rows.iter().any(|row| row.session == session && row.running && !row.current && row.pid == Some(server))
}

#[tauri::command]
pub async fn stop_cli_session(store: State<'_, Mutex<Store>>, source: String, host: Option<String>, session: String, server: u32) -> Result<(), String> {
    let source = store.lock().unwrap().session(&source).filter(|meta| agents::attaches(&meta.command)).ok_or("The current conversation is closed. Reopen it and try again.")?;
    // Both checks matter. The user may still see a stale picker row, and a process can
    // exit or change sessions between refreshing that row and the stop on the host.
    let sessions = discover(host.clone(), Some(source)).await?;
    if !can_stop(&sessions, &session, server) {
        return Err("This session changed or stopped. Refresh the list and choose a different running session.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let pid = server.to_string();
        let mut args = vec!["--stop", &session, "--server", &pid];
        if let Some(name) = host.as_deref() {
            args.extend(["--on", name]);
        }
        let bytes = connect(&args, "stop this session")?;
        if serde_json::from_slice::<serde_json::Value>(&bytes).is_ok_and(|value| value["ok"] == true) {
            return Ok(());
        }
        Err("Agent CLI did not confirm the stop. Refresh the list before trying again.".to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn open_cli_session(store: State<'_, Mutex<Store>>, sessions: State<'_, crate::ipc::Sessions>, host: Option<String>, session: String, fresh_from: Option<String>) -> Result<String, String> {
    // Recheck the index. Neither the directory to run in nor the executable comes from page input.
    let entry = discover(host.clone(), None).await?.into_iter().find(|row| row.session == session).ok_or("This session is no longer on the selected host. Refresh to see the available sessions.")?;
    let mut store = store.lock().unwrap();
    let previous = fresh_from
        .as_deref()
        .and_then(|id| store.session(id))
        .filter(|source| !entry.private && entry.saved == Some(true) && attach::host(&source.command) == host.as_deref() && sessions.fresh.lock().unwrap().contains(source, &session));
    let id = remember(&mut store, host.as_deref(), entry, previous.as_ref())?;
    if let Some(source) = previous {
        sessions.fresh.lock().unwrap().opened(&source, &session);
    }
    Ok(id)
}

fn remember(store: &mut Store, host: Option<&str>, entry: CliSession, previous: Option<&SessionMeta>) -> Result<String, String> {
    if !valid_session(&entry.session) {
        return Err("Agent CLI returned an invalid session identifier. No session was opened.".into());
    }
    if entry.private && !entry.running {
        return Err("The private session is no longer running. Refresh the list and choose a live session.".into());
    }
    if host.is_none() && !entry.running && !Path::new(&entry.cwd).is_dir() {
        return Err(format!("Cannot open the saved folder {}. The conversation is unchanged. Restore the folder or mount its drive and retry.", entry.cwd));
    }
    let existing = store.sessions().into_iter().find(|meta| agents::attaches(&meta.command) && attach::host(&meta.command) == host && meta.agent_session == entry.session);
    // A CLI id is scoped to its host. Resolve it once, to the window's id, on first attachment.
    let (parent_host, parent) = match &entry.starter {
        Some(starter) => (Some(starter.host.as_str()).filter(|host| *host != "local"), &starter.session),
        None => (host, &entry.started_by),
    };
    let own = parent_host == host && *parent == entry.session;
    let parent = if existing.is_none() && store.thread_groups_enabled() && entry.running && !entry.private && !own && valid_session(parent) {
        store.sessions().into_iter().find(|row| !row.private && agents::attaches(&row.command) && attach::host(&row.command) == parent_host && row.agent_session == *parent).map(|row| row.id)
    } else {
        None
    };
    let mut meta = existing.unwrap_or_else(|| SessionMeta {
        parent: parent.unwrap_or_default(),
        id: crate::ipc::new_id(),
        command: attach::on_host(&default_command(), host),
        agent_session: entry.session,
        title: entry.title,
        ..Default::default()
    });
    meta.private |= entry.private;
    // Older hosts do not advertise transfer metadata. Only a negotiated live update can clear the restriction.
    if !meta.private
        && let Some(transfer) = entry.transfer
    {
        meta.extra.insert("thread_transfer".into(), serde_json::json!(transfer));
    }
    if meta.private {
        attach::require_private(&mut meta.command);
        meta.extra.remove("previous_ade");
    } else if let Some(source) = previous
        && !source.private
        && source.id != meta.id
        && attach::host(&source.command) == host
    {
        meta.extra.insert("previous_ade".into(), serde_json::Value::String(source.id.clone()));
    }
    if host.is_some() {
        meta.extra.remove("remote_repository");
        if !meta.private
            && let Some(identity) = entry.repository
        {
            meta.extra.insert("remote_repository".into(), identity);
        }
        meta.extra.insert("remote_cwd".into(), serde_json::Value::String(entry.cwd));
        meta.separate_remote_cwd(&store.root);
        // Only our scratch tree can be created here. An explicit local project,
        // if one was chosen when the session was started, is kept as it was.
        if Path::new(&meta.project) == ade_core::workspace::scratch_root(&store.root) {
            let dir = ade_core::workspace::scratch_root(&store.root).join(&meta.id);
            if Path::new(&meta.cwd) != dir || dir.file_name().and_then(|part| part.to_str()) != Some(meta.id.as_str()) {
                return Err("The session has an invalid local folder. Reopen it from the host's session list.".into());
            }
            std::fs::create_dir_all(&dir).map_err(|error| format!("Cannot prepare a local draft folder ({error}). The remote session is unchanged. Check the disk and retry."))?;
        }
    } else {
        meta.cwd = entry.cwd;
    }
    meta.archived = false;
    meta.updated = store::now_ms();
    let id = meta.id.clone();
    store.save_session(meta)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_legacy_host_without_counts_is_readable_but_has_no_stop_action() {
        let source = SessionMeta { command: default_command(), cwd: "/local".into(), agent_session: "a".into(), ..SessionMeta::default() };
        let listed = rows(br#"[{"session":"old","title":"Old","cwd":"/local","running":true,"busy":false,"current":true}]"#, None, Some(&source)).unwrap();
        let old = &listed[0];
        assert!(old.same_workspace && !old.current);
        assert_eq!((old.updated, old.turns, old.saved, old.pid), (None, None, None, None));
        assert!(!can_stop(&listed, "old", 123));
    }

    #[test]
    fn the_host_decides_workspace_membership_and_stop_needs_the_same_live_session_and_process() {
        let mut source = SessionMeta { command: attach::on_host(&default_command(), Some("peer")), cwd: "/local/scratch".into(), agent_session: "a".into(), ..SessionMeta::default() };
        source.extra.insert("remote_cwd".into(), serde_json::json!("/project"));
        let data = br#"[
            {"session":"a","title":"Current","cwd":"/project","running":true,"busy":false,"pid":42},
            {"session":"b","title":"Other","cwd":"/local/scratch","running":true,"busy":false,"pid":43,"updated":456,"turns":2,"saved":true},
            {"session":"c","title":"Hidden","cwd":"/project","running":true,"busy":false,"pid":44,"updated":123,"turns":9,"saved":true,"private":true},
            {"session":"d","title":"Saved","cwd":"/project","running":false,"busy":false,"pid":45}
        ]"#;
        let listed = rows(data, Some("peer"), Some(&source)).unwrap();
        assert!(listed[0].current && listed[0].same_workspace);
        assert!(!listed[1].current && !listed[1].same_workspace);
        assert_eq!((listed[1].turns, listed[1].updated), (Some(2), Some(456)));
        assert_eq!(listed[2].title, "Private session");
        assert_eq!((listed[2].turns, listed[2].updated, listed[2].saved), (None, None, Some(false)));
        assert_eq!(listed[3].pid, None);
        assert!(can_stop(&listed, "b", 43));
        for (id, pid) in [("a", 42), ("b", 44), ("c", 1), ("d", 45), ("--on", 43)] {
            assert!(!can_stop(&listed, id, pid));
        }
        for host in [None, Some("elsewhere")] {
            assert!(rows(data, host, Some(&source)).unwrap().iter().all(|row| !row.current && !row.same_workspace));
        }
        assert!(rows(b"invalid", None, None).is_err());
    }

    #[test]
    fn private_cli_metadata_and_drafts_never_reach_the_window_index() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let row: CliSession = serde_json::from_value(serde_json::json!({
            "session": "secret-123", "title": "private name", "cwd": home.path(),
            "private": true, "running": true, "busy": false
        }))
        .unwrap();
        let id = remember(&mut store, None, row, None).unwrap();
        let mut meta = store.session(&id).unwrap();
        meta.draft = "private draft".into();
        meta.stash.push("private stash".into());
        store.save_session(meta).unwrap();
        assert_eq!(store.session(&id).unwrap().draft, "private draft");
        assert_eq!(store.sessions()[0].title, "Private session");
        assert!(store.open_session(&id).is_err());
        let index = std::fs::read(home.path().join("index.log")).unwrap();
        assert!(!String::from_utf8_lossy(&index).contains("private"));
        assert!(!String::from_utf8_lossy(&index).contains("secret-123"));
        drop(store);
        assert!(Store::open(home.path()).unwrap().session(&id).is_none());
    }

    #[test]
    fn a_remote_session_never_turns_a_host_directory_into_a_local_workspace() {
        let home = tempfile::tempdir().unwrap();
        let same_name = tempfile::tempdir().unwrap();
        let cwd = same_name.path().to_string_lossy().to_string();
        std::fs::write(same_name.path().join("only-on-this-machine"), "local data").unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let entry = |cwd: String| CliSession { session: "123-abc".into(), cwd, title: "remote".into(), ..CliSession::default() };
        let id = remember(&mut store, Some("studio"), entry(cwd.clone()), None).unwrap();
        let meta = store.session(&id).unwrap();
        assert_ne!(meta.cwd, cwd);
        assert!(Path::new(&meta.cwd).is_dir());
        assert_eq!(meta.extra["remote_cwd"], cwd);
        assert_eq!(meta.remote_cwd(), Some(cwd.as_str()));
        assert_ne!(meta.project(), cwd);
        assert!(ade_core::files::list(Path::new(&meta.cwd)).unwrap().is_empty());
        store.save_session(SessionMeta { draft: "unsent".into(), ..meta.clone() }).unwrap();
        drop(store);
        let mut store = Store::open(home.path()).unwrap();
        assert_eq!(remember(&mut store, Some("studio"), entry("/moved/topic".into()), None).unwrap(), id);
        let moved = store.session(&id).unwrap();
        assert_eq!(moved.cwd, meta.cwd);
        assert_eq!(moved.extra["remote_cwd"], "/moved/topic");
        assert_eq!(moved.draft, "unsent");
        assert_eq!(std::fs::read_to_string(same_name.path().join("only-on-this-machine")).unwrap(), "local data");
    }

    #[test]
    fn an_old_remote_reference_cannot_authorize_reading_the_same_path_here() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let command = attach::on_host(&default_command(), Some("peer"));
        let meta = SessionMeta { id: "kept".into(), cwd: "/old/project".into(), agent_session: "original".into(), command, draft: "old draft".into(), ..Default::default() };
        store.save_session(meta).unwrap();
        drop(store);
        let reloaded = Store::open(home.path()).unwrap().session("kept").unwrap();
        assert_eq!(reloaded.draft, "old draft");
        assert_ne!(reloaded.cwd, "/old/project");
        assert_ne!(reloaded.project(), "/old/project");
        assert_eq!(reloaded.extra["remote_cwd"], "/old/project");
    }

    #[test]
    fn only_a_managed_session_on_the_starters_host_joins_its_group() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = Store::open(temp.path()).unwrap();
        store.set_key(None, &["sidebar", "threadGroupsEnabled"], Some(true.into())).unwrap();
        let row = || rows(br#"[{"session":"child","started_by":"root","running":true,"title":"Child","busy":true,"cwd":"/work"}]"#, None, None).unwrap().remove(0);
        let source = remember(&mut store, None, CliSession { session: "root".into(), started_by: String::new(), ..row() }, None).unwrap();
        let other = remember(&mut store, Some("studio"), row(), None).unwrap();
        assert!(store.session(&other).unwrap().parent.is_empty());
        let child = remember(&mut store, None, row(), None).unwrap();
        let saved = store.session(&child).unwrap();
        assert_eq!(saved.parent, source);
        assert!(saved.extra["sidebar"]["group"].is_string());
        assert_eq!(saved.extra["sidebar"]["group"], store.session(&source).unwrap().extra["sidebar"]["group"]);
        assert!(serde_json::to_value(row()).unwrap().get("started_by").is_none());
    }

    #[test]
    fn a_session_started_from_another_computer_joins_only_the_group_of_the_starter_there() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = Store::open(temp.path()).unwrap();
        store.set_key(None, &["sidebar", "threadGroupsEnabled"], Some(true.into())).unwrap();
        let open = |store: &mut Store, host: Option<&str>, row: serde_json::Value| {
            let mut entry = serde_json::json!({"running": true, "title": "T", "busy": true, "cwd": "/work"});
            entry.as_object_mut().unwrap().extend(row.as_object().unwrap().clone());
            let id = remember(store, host, rows(serde_json::json!([entry]).to_string().as_bytes(), host, None).unwrap().remove(0), None).unwrap();
            store.session(&id).unwrap()
        };
        let root = |session: &str| serde_json::json!({"session": session});
        let (here, studio) = (open(&mut store, None, root("root")), open(&mut store, Some("studio"), root("root")));
        let child = |session: &str, host: &str| serde_json::json!({"session": session, "starter": {"host": host, "session": "root"}});
        // Started from this computer on `studio`, where a session of the same id runs, and the other way round.
        assert_eq!(open(&mut store, Some("studio"), child("a", "local")).parent, here.id);
        assert_eq!(open(&mut store, None, child("b", "studio")).parent, studio.id);
        assert_eq!(open(&mut store, Some("nas"), child("c", "studio")).parent, studio.id);
        assert_eq!(open(&mut store, Some("nas"), child("root", "local")).parent, here.id, "the same id on another computer is another session");
        assert_eq!(open(&mut store, Some("studio"), child("e", "unknown")).parent, "");
        assert!(
            serde_json::to_value(rows(br#"[{"session":"x","starter":{"host":"local","session":"root"},"running":true,"title":"","busy":false,"cwd":""}]"#, None, None).unwrap().remove(0))
                .unwrap()
                .get("starter")
                .is_none()
        );
    }

    #[test]
    fn reopening_reuses_the_local_draft_and_never_joins_equal_ids_on_different_hosts() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = Store::open(temp.path()).unwrap();
        let entry = || CliSession { session: "123-abc".into(), cwd: temp.path().to_string_lossy().to_string(), title: "initial".into(), ..CliSession::default() };
        let id = remember(&mut store, None, entry(), None).unwrap();
        store.save_session(SessionMeta { draft: "resume here".into(), title: "renamed".into(), archived: true, ..store.session(&id).unwrap() }).unwrap();
        assert_eq!(remember(&mut store, None, entry(), None).unwrap(), id);
        let reopened = store.session(&id).unwrap();
        assert!(!reopened.archived);
        assert_eq!((reopened.draft.as_str(), reopened.title.as_str()), ("resume here", "renamed"));
        assert_ne!(remember(&mut store, Some("studio"), entry(), None).unwrap(), id);
        assert_eq!(store.sessions().len(), 2);
        assert!(!store.session_log(&id).exists());
        let missing = CliSession { cwd: temp.path().join("unmounted").to_string_lossy().into(), ..entry() };
        assert!(remember(&mut store, None, missing, None).is_err());
        assert_eq!(store.session(&id), Some(reopened));
    }
}
