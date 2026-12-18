//! The thread's commands: a stored session's records, as the transcript draws them, and the links in them.

use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use ade_core::document::{is_document, local_file};
use ade_core::event::{self, Event, Record};
use ade_core::store::{self, Store};
use base64::Engine as _;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

#[derive(Debug, Serialize, specta::Type)]
pub struct Transcript {
    pub records: Vec<Record>,
    /// The `seq` the thread showed when it was last left: the "new since your last visit" line goes after it.
    pub seen: Option<u64>,
    /// The composer's text when the session was last left, or the prompt a rewind took back.
    pub draft: String,
    pub working: bool,
    pub project_name: Option<String>,
    pub waiting: Option<String>,
    pub remote_host: Option<String>,
    pub unreachable: bool,
    /// Enter sends the prompt; otherwise mod+Enter does.
    pub enter_sends: bool,
    /// The command line of the session's agent, `agent acp` when it stores none.
    pub command: Vec<String>,
}

/// The records of session `id`, without those a rewind retired.
#[tauri::command]
pub fn session_records(store: State<Mutex<Store>>, id: String) -> Result<Transcript, String> {
    let store = store.lock().unwrap();
    // The id names a file under the store, so only an indexed session's log is read.
    let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    let (working, enter_sends) = (store.running().contains(&id), store.settings(Some(meta.project())).enter_sends);
    let command = crate::ipc::command_of(&meta);
    let remote_host = ade_core::agents::attach::host(&command).filter(|_| ade_core::agents::attaches(&command)).map(str::to_owned);
    let unreachable = remote_host.is_some() && store.unreachable().contains(&id);
    let project = meta.project();
    let project_name = (!project.is_empty() && Path::new(project) != ade_core::workspace::scratch_root(&store.root)).then(|| ade_core::projects::name_of(project));
    let waiting = meta.wake.as_ref().map(ade_core::wake::Wake::status);
    Ok(Transcript {
        project_name,
        waiting,
        remote_host,
        unreachable,
        records: event::retire(store::read_records(&store.session_log(&id))),
        seen: meta.seen,
        draft: meta.draft,
        working,
        enter_sends,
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

#[tauri::command]
pub fn save_draft(store: State<Mutex<Store>>, id: String, draft: String) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let Some(mut meta) = store.session(&id) else { return Ok(()) };
    if meta.draft == draft {
        return Ok(());
    }
    meta.draft = draft;
    store.save_session(meta)
}

/// Copies through the chosen turn, beside the source in its folder or as a fork from its current commit.
#[tauri::command]
pub async fn copy_thread(app: AppHandle, store: State<'_, Mutex<Store>>, id: String, turns: usize, quote: Option<String>, side: bool, consent: Option<String>) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let source = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    let (_, records) = store.open_session(&id)?;
    let records = event::retire(records);
    let at = store::now_ms();
    let copied: Vec<_> = ade_core::turn::fork_events(&records, turns).into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at, event }).collect();
    let child = crate::ipc::new_id();
    let project = source.project().to_owned();
    let creation = if side { None } else { ade_core::workspace::fork_creation(Path::new(&source.cwd), &store.root, &child) };
    let cwd = creation.as_ref().map(|plan| plan.path.to_string_lossy().into_owned()).unwrap_or(source.cwd);
    let kind = if side { "Side chat" } else { "Fork" };
    let draft = quote.map(|text| text.trim().lines().map(|line| format!("> {line}")).collect::<Vec<_>>().join("\n") + "\n\n").unwrap_or_default();
    let title = if source.title.is_empty() { "New session" } else { &source.title };
    let meta = store::SessionMeta {
        id: child.clone(),
        title: format!("{kind} of {title}"),
        project: project.clone(),
        cwd,
        command: source.command,
        forked_from: id,
        side,
        handoff: true,
        draft,
        updated: at,
        ..Default::default()
    };
    let (mut log, _) = store.open_session(&child)?;
    if let Err(error) = log.append(&copied).and_then(|()| store.save_session(meta))
        && store.session(&child).is_none()
    {
        drop(log);
        let _ = std::fs::remove_file(store.session_log(&child));
        return Err(error);
    }
    if let Some(plan) = creation {
        crate::ipc::prepare_worktree(&app, &store, &project, plan, consent)?;
    }
    drop(store);
    app.emit_to("main", "thread-copy-opened", (child, side)).map_err(|error| error.to_string())
}

/// "Rewind to here" on the `nth` prompt the thread shows: it and all after it are retired (mechanic 5), the next prompt
/// starts a new agent session with the history that is left (mechanic 16), and the prompt goes back into the draft.
#[tauri::command]
pub fn rewind_session(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, id: String, nth: usize) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    if store.running().contains(&id) {
        return Err("A turn is running".into());
    }
    if meta.archived {
        return Err("This session is archived".into());
    }
    if store.unreachable().contains(&id) {
        return Err("The session host is unreachable".into());
    }
    // The agent remembers the rewound turns, so the next prompt starts a new one.
    sessions.forget(&id);
    let (mut log, records) = store.open_session(&id)?;
    let next = records.last().map_or(0, |record| record.seq + 1);
    let (from, text) = event::retire(records)
        .into_iter()
        .filter_map(|record| match record.event {
            Event::User { text, .. } => Some((record.seq, text)),
            _ => None,
        })
        .nth(nth)
        .ok_or_else(|| format!("no prompt {nth}"))?;
    log.append(&[Record { seq: next, at: store::now_ms(), event: Event::Rewind { from } }])?;
    meta.agent_session.clear();
    meta.handoff = true;
    meta.draft = text;
    store.save_session(meta)
}

/// Opens a link from session `id`'s thread: a web or mail link in the browser, a document in its app, any other file
/// that exists only in its folder. `ade://session/` links the page opens itself.
#[tauri::command]
pub async fn open_link(store: State<'_, Mutex<Store>>, id: String, url: String) -> Result<(), String> {
    if ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme)) {
        return open::that_detached(&url).map_err(|error| error.to_string());
    }
    let cwd = store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?.cwd;
    open_local(&url, &cwd)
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
