//! The thread's commands: a stored session's records, as the transcript draws them, and the links in them.

use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use ade_core::agents;
use ade_core::document::{is_document, local_file};
use ade_core::event::{self, Event, Record};
use ade_core::store::{self, Store};
use base64::Engine as _;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};

#[derive(Debug, Serialize, specta::Type)]
pub struct Transcript {
    pub previous_session: Option<String>,
    pub records: Vec<Record>,
    /// The `seq` the thread showed when it was last left: the "new since your last visit" line goes after it.
    pub seen: Option<u64>,
    /// The composer's text when the session was last left, or the prompt a rewind took back.
    pub draft: String,
    pub draft_attachments: Vec<String>,
    /// Intent only. The CLI's one-use confirmation never leaves the live window.
    pub draft_fresh: bool,
    pub worktree_setup: Vec<String>,
    pub setup_status: Option<String>,
    pub served: bool,
    pub working: bool,
    /// Enter sends the prompt; otherwise mod+Enter does.
    pub enter_sends: bool,
    /// Visibility follows the current project, including a managed policy.
    pub tool_calls: store::ToolCalls,
    /// The command line of the session's agent, `agent acp` when it stores none.
    pub command: Vec<String>,
}

/// The records of session `id`, without those a rewind retired.
#[tauri::command]
pub fn session_records(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, id: String) -> Result<Transcript, String> {
    let store = store.lock().unwrap();
    // The id names a file under the store, so only an indexed session's log is read.
    let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    let working = store.running().contains(&id);
    let settings = store.settings(Some(meta.project()));
    let command = crate::ipc::command_of(&meta);
    let records = sessions.records(&store, &meta)?;
    let served = agents::attaches(&crate::ipc::launch_of(&store, &meta).0);
    Ok(Transcript {
        previous_session: crate::ipc::previous::source(&store, &meta).map(|previous| previous.id),
        records,
        seen: meta.seen,
        draft_fresh: fresh_draft(&meta),
        draft: meta.draft,
        draft_attachments: meta.draft_attachments,
        worktree_setup: meta.worktree_setup,
        setup_status: meta.extra.get("setup_status").and_then(Value::as_str).map(String::from),
        served,
        working,
        enter_sends: settings.enter_sends,
        tool_calls: settings.tool_calls,
        command,
    })
}

/// Remembers `seq` as the last record session `id`'s thread showed, when the thread is left.
#[tauri::command]
pub fn mark_seen(store: State<Mutex<Store>>, id: String, seq: u64) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let Some(mut meta) = store.session(&id) else { return Ok(()) };
    if meta.seen == Some(seq) {
        return Ok(());
    }
    meta.seen = Some(seq);
    store.save_session(meta)
}

#[tauri::command]
pub fn rename_session(store: State<Mutex<Store>>, id: String, title: String) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    meta.title = title;
    store.save_session(meta)
}

/// The files of session `id`'s folder, for the composer's `@` menu.
#[tauri::command]
pub async fn session_files(store: State<'_, Mutex<Store>>, id: String) -> Result<Vec<String>, String> {
    let cwd = store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?.cwd;
    ade_core::files::list(Path::new(&cwd))
}

/// An image attachment as a data URL, for its preview in a prompt's row; None for any other file.
#[tauri::command]
pub async fn attachment_preview(store: State<'_, Mutex<Store>>, path: String) -> Result<Option<String>, String> {
    let blobs = store.lock().unwrap().blobs();
    // Only the store's own attachments: a stored prompt must not read any file the page names.
    let path = Path::new(&path).canonicalize().map_err(|error| error.to_string())?;
    if !path.starts_with(blobs.canonicalize().map_err(|error| error.to_string())?) {
        return Ok(None);
    }
    let Some(mime) = ade_core::prompt::image_mime(&path.to_string_lossy()) else { return Ok(None) };
    let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
    Ok(Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))))
}

/// A stored upload is private to the draft that references it. A restored preview must not upload it twice.
#[tauri::command]
pub async fn draft_attachment(store: State<'_, Mutex<Store>>, sessions: State<'_, crate::ipc::Sessions>, id: String, path: String) -> Result<tauri::ipc::Response, String> {
    {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or("This session is closed.")?;
        if !meta.draft_attachments.contains(&path) {
            return Err("This file is no longer in the draft.".into());
        }
        if meta.private {
            return Ok(tauri::ipc::Response::new(sessions.uploads.read(&id, &path)?.to_vec()));
        }
        crate::ipc::validate_attachments(&store, std::slice::from_ref(&path))?;
    }
    let bytes = std::fs::read(&path).map_err(|error| format!("Cannot reopen this attachment ({error}). Attach it again."))?;
    Ok(tauri::ipc::Response::new(bytes))
}

const DRAFT_FRESH: &str = "draft_fresh";

fn fresh_draft(meta: &store::SessionMeta) -> bool {
    !meta.private && meta.extra.get(DRAFT_FRESH).and_then(Value::as_bool) == Some(true)
}

fn set_fresh_draft(meta: &mut store::SessionMeta, fresh: bool) {
    // Store::save_session restores omitted extension fields from the previous
    // record for older clients. Clearing a previously set flag needs an explicit false.
    if !meta.private && (fresh || meta.extra.contains_key(DRAFT_FRESH)) {
        meta.extra.insert(DRAFT_FRESH.into(), Value::Bool(fresh));
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftFresh {
    previous: bool,
    value: bool,
}

#[tauri::command]
pub fn save_draft(
    app: AppHandle,
    id: String,
    draft: String,
    attachments: Option<Vec<String>>,
    previous: Option<String>,
    previous_attachments: Option<Vec<String>>,
    fresh: Option<DraftFresh>,
) -> Result<(), String> {
    let store = app.state::<Mutex<Store>>();
    let mut store = store.lock().unwrap();
    let Some(mut meta) = store.session(&id) else { return Ok(()) };
    let prior = fresh_draft(&meta);
    // Older clients edit the draft text without making a decision about /clear.
    let fresh = fresh.unwrap_or(DraftFresh { previous: prior, value: prior });
    if fresh.value && meta.private {
        return Err("Private conversations require a separate confirmation to clear.".into());
    }
    if prior == fresh.value && meta.draft == draft && attachments.as_ref().is_none_or(|paths| *paths == meta.draft_attachments) {
        return Ok(());
    }
    if prior != fresh.previous || previous.is_some_and(|text| text != meta.draft) || previous_attachments.is_some_and(|paths| paths != meta.draft_attachments) {
        return Err("The draft changed in another window. Copy your text, reopen this chat and merge your changes.".into());
    }
    if let Some(paths) = attachments
        && meta.draft_attachments != paths
    {
        if meta.private {
            app.state::<crate::ipc::Sessions>().save_private_draft(&id, &paths)?;
        } else {
            crate::ipc::validate_attachments(&store, &paths)?;
        }
        meta.draft_attachments = paths;
    }
    set_fresh_draft(&mut meta, fresh.value);
    meta.draft = draft;
    store.save_session(meta)
}

/// A server owns its rewind points and file snapshots. For adapters with a local log the next
/// prompt hands the remaining context to a new agent session.
#[tauri::command]
pub async fn rewind_session(app: AppHandle, id: String, nth: usize, files: bool, expected: String) -> Result<String, String> {
    let store = app.state::<Mutex<Store>>();
    let sessions = app.state::<crate::ipc::Sessions>();
    let (served, prior) = {
        let mut store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        if store.running().contains(&id) {
            return Err("A turn is running. Stop it before rewinding.".into());
        }
        let served = agents::attaches(&crate::ipc::launch_of(&store, &meta).0);
        if !served {
            if files {
                return Err("This adapter has no file snapshots. Rewind the conversation only.".into());
            }
            return rewind_local(&mut store, &sessions, meta, nth, &expected);
        }
        (meta.agent_session, meta.draft)
    };
    let reply = crate::ipc::control(&app, &id, serde_json::json!({"method":"rewind","nth":nth,"files":files,"expected":expected})).await?;
    let draft = reply.draft.ok_or("The server did not return the prompt. Check the conversation before trying again.")?;
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or("The original session was closed.")?;
    if meta.agent_session != served {
        return Err("The active session changed during the rewind. Reopen the original session.".into());
    }
    if meta.draft == prior {
        restore_prompt(&mut meta, draft, Vec::new());
    } else {
        meta.stash.push(draft);
    }
    store.save_session(meta)?;
    Ok(reply.text)
}

fn restore_prompt(meta: &mut store::SessionMeta, text: String, attachments: Vec<String>) {
    if !meta.draft.is_empty() && meta.draft != text {
        meta.stash.push(std::mem::take(&mut meta.draft));
    }
    set_fresh_draft(meta, false);
    meta.draft = text;
    meta.draft_attachments = attachments;
}

fn rewind_local(store: &mut Store, sessions: &crate::ipc::Sessions, mut meta: store::SessionMeta, nth: usize, expected: &str) -> Result<String, String> {
    let id = meta.id.clone();
    let (mut log, records) = store.open_session(&id)?;
    let next = records.last().map_or(0, |record| record.seq + 1);
    let (from, text, attachments) = event::retire(records)
        .into_iter()
        .filter_map(|record| match record.event {
            Event::User { text, attachments } => Some((record.seq, text, attachments)),
            _ => None,
        })
        .nth(nth)
        .ok_or_else(|| format!("no prompt {nth}"))?;
    if text != expected {
        return Err("The conversation changed. Select the prompt again.".into());
    }
    sessions.forget(&id);
    log.append(&[Record { seq: next, at: store::now_ms(), event: Event::Rewind { from } }])?;
    meta.agent_session.clear();
    meta.handoff = true;
    restore_prompt(&mut meta, text, attachments);
    store.save_session(meta)?;
    Ok("Rewound the conversation".into())
}

/// Opens a link from session `id`'s thread: a web or mail link in the browser, a document in its app, any other file
/// that exists only in its folder. `ade://session/` links the page opens itself.
#[tauri::command]
pub async fn open_link(store: State<'_, Mutex<Store>>, id: String, url: String) -> Result<(), String> {
    if ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme)) {
        return open::that_detached(&url).map_err(|error| error.to_string());
    }
    let session = store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?;
    let cwd = crate::files::local_folder(&session)?;
    open_local(&url, &cwd.to_string_lossy())
}

/// Opens a link a terminal in `cwd` printed, as `open_link` opens one from a thread.
#[tauri::command]
pub async fn open_terminal_link(cwd: String, url: String) -> Result<(), String> {
    if url.starts_with("https://") || url.starts_with("http://") {
        return open::that_detached(&url).map_err(|error| error.to_string());
    }
    open_local(&url, &cwd)
}

fn open_local(url: &str, cwd: &str) -> Result<(), String> {
    let Some(path) = local_file(url, cwd) else { return Ok(()) };
    let opened = if is_document(&path) { open::that_detached(&path) } else { reveal(&path) };
    opened.map_err(|error| error.to_string())
}

/// Shows `path` in its folder without opening it. macOS's `open` on the folder would launch it when the folder is an
/// app bundle, such as `Evil.app` for a link to `Evil.app/x`, so Finder selects the path instead.
fn reveal(path: &Path) -> std::io::Result<()> {
    if cfg!(target_os = "macos") {
        return Command::new("open").arg("-R").arg(path).status().map(drop);
    }
    open::that_detached(path.parent().unwrap_or(path))
}
