//! The thread's commands: a stored session's records, as the transcript draws them, and the links in them.

use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use ade_core::document::{is_document, local_file};
use ade_core::event::{self, Record};
use ade_core::store::{self, Store};
use serde::Serialize;
use tauri::State;

#[derive(Debug, Serialize, specta::Type)]
pub struct Transcript {
    pub records: Vec<Record>,
    /// The `seq` the thread showed when it was last left: the "new since your last visit" line goes after it.
    pub seen: Option<u64>,
}

/// The records of session `id`, without those a rewind retired.
#[tauri::command]
pub fn session_records(store: State<Mutex<Store>>, id: String) -> Result<Transcript, String> {
    let store = store.lock().unwrap();
    // The id names a file under the store, so only an indexed session's log is read.
    let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    Ok(Transcript { records: event::retire(store::read_records(&store.session_log(&id))), seen: meta.seen })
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

/// Opens a link from session `id`'s thread: a web or mail link in the browser, a document in its app, any other file
/// that exists only in its folder. `ade://session/` links the page opens itself.
#[tauri::command]
pub async fn open_link(store: State<'_, Mutex<Store>>, id: String, url: String) -> Result<(), String> {
    if ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme)) {
        return open::that_detached(&url).map_err(|error| error.to_string());
    }
    let cwd = store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?.cwd;
    let Some(path) = local_file(&url, &cwd) else { return Ok(()) };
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
