//! The Files tab's commands (#508): a session folder's listing with its git status, and reading and saving one file.

use std::collections::HashMap;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ade_core::store::Store;
use serde::Serialize;
use tauri::State;

/// Past this a file does not open in the editor (the gpui ADE's `EDITOR_LIMIT`).
const EDITOR_LIMIT: u64 = 4 << 20;

#[derive(Debug, Serialize, specta::Type)]
pub struct FileListing {
    /// Relative to the session's folder, `/`-separated.
    pub paths: Vec<String>,
    /// Each changed path's `git status` letter: A, M, D, U (untracked) or ! (conflicted).
    pub changes: HashMap<String, String>,
}

#[tauri::command]
pub async fn session_listing(store: State<'_, Mutex<Store>>, id: String) -> Result<FileListing, String> {
    let cwd = cwd_of(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let listing = ade_core::files::read(&cwd)?;
        let changes = listing.changes.into_iter().map(|(path, change)| (path, change.letter().to_string())).collect();
        Ok(FileListing { paths: listing.paths, changes })
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The lines of session `id`'s files that hold `query`, case aside, through `git grep`.
#[tauri::command]
pub async fn search_files(store: State<'_, Mutex<Store>>, id: String, query: String) -> Result<Vec<ade_core::files::Found>, String> {
    let cwd = cwd_of(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || ade_core::files::grep(&cwd, &query)).await.map_err(|error| error.to_string())?
}

/// A session whose prompts or replies hold the searched words, with the first line that does.
#[derive(Debug, Serialize, specta::Type)]
pub struct SessionHit {
    pub id: String,
    pub line: String,
}

/// The sessions whose prompts or replies hold `query`, case aside; a scan of every session log.
#[tauri::command]
pub async fn search_sessions(store: State<'_, Mutex<Store>>, query: String) -> Result<Vec<SessionHit>, String> {
    let root = store.lock().unwrap().root.clone();
    let hits = tauri::async_runtime::spawn_blocking(move || ade_core::store::search_sessions(&root, &query)).await.map_err(|error| error.to_string())?;
    Ok(hits.into_iter().map(|(id, line)| SessionHit { id, line }).collect())
}

#[tauri::command]
pub async fn file_blame(store: State<'_, Mutex<Store>>, id: String, path: String, line: u32) -> Result<Option<ade_core::files::Blame>, String> {
    let cwd = cwd_of(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        inside(&cwd, &path)?;
        Ok(ade_core::files::blame_line(&cwd, &path, line))
    })
    .await
    .map_err(|error| error.to_string())?
}

/// An image shown inside the Files tab. The browser decodes it as an image, including SVG.
#[tauri::command]
pub async fn read_image_file(store: State<'_, Mutex<Store>>, id: String, path: String) -> Result<String, String> {
    use base64::Engine as _;
    let file = inside(&cwd_of(&store, &id)?, &path)?;
    let mime = ade_core::prompt::image_mime(&path)
        .or_else(|| match Path::new(&path).extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "bmp" => Some("image/bmp"),
            "ico" => Some("image/x-icon"),
            "svg" => Some("image/svg+xml"),
            _ => None,
        })
        .ok_or_else(|| format!("{path} is not a supported image."))?;
    let mut bytes = Vec::new();
    std::fs::File::open(file).and_then(|f| f.take(EDITOR_LIMIT + 1).read_to_end(&mut bytes)).map_err(|error| format!("Cannot open {path}: {error}"))?;
    if bytes.len() as u64 > EDITOR_LIMIT {
        return Err(format!("{path} is over 4 MiB, too large to preview here."));
    }
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// The text of `path` in session `id`'s folder.
#[tauri::command]
pub async fn read_text_file(store: State<'_, Mutex<Store>>, id: String, path: String) -> Result<Option<String>, String> {
    let file = inside(&cwd_of(&store, &id)?, &path)?;
    let mut handle = match std::fs::File::open(&file) {
        Ok(handle) => handle,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Cannot open {path}: {error}")),
    };
    read_editor_text(&mut handle, &path).map(Some)
}

fn read_editor_text(file: &mut std::fs::File, path: &str) -> Result<String, String> {
    let mut text = String::new();
    file.take(EDITOR_LIMIT + 1).read_to_string(&mut text).map_err(|error| format!("Cannot read {path}: {error}"))?;
    if text.len() as u64 > EDITOR_LIMIT {
        return Err(format!("{path} is over 4 MiB, too large to edit here."));
    }
    Ok(text)
}

/// A missing expectation means the user chose to restore a deleted file. Exclusive creation preserves any replacement.
#[tauri::command]
pub async fn write_text_file(store: State<'_, Mutex<Store>>, id: String, path: String, expected: Option<String>, text: String) -> Result<(), String> {
    let file = inside(&cwd_of(&store, &id)?, &path)?;
    write_editor_text(&file, &path, expected.as_deref(), &text)
}

fn write_editor_text(file: &Path, path: &str, expected: Option<&str>, text: &str) -> Result<(), String> {
    let mut handle = if let Some(expected) = expected {
        let mut handle = std::fs::OpenOptions::new().read(true).write(true).open(file).map_err(|error| format!("Cannot save {path}: {error}"))?;
        if read_editor_text(&mut handle, path)? != expected {
            return Err(format!("{path} changed on disk."));
        }
        handle.rewind().map_err(|error| format!("Cannot save {path}: {error}"))?;
        handle
    } else {
        std::fs::File::create_new(file).map_err(|error| format!("Cannot restore {path}: {error}"))?
    };
    handle.write_all(text.as_bytes()).and_then(|()| handle.set_len(text.len() as u64)).map_err(|error| format!("Cannot save {path}: {error}"))
}

fn cwd_of(store: &State<'_, Mutex<Store>>, id: &str) -> Result<PathBuf, String> {
    Ok(PathBuf::from(store.lock().unwrap().session(id).ok_or_else(|| format!("no session {id}"))?.cwd))
}

/// `path` under `cwd`, refused when it leaves the folder (`..`, an absolute path, a symlink out).
fn inside(cwd: &Path, path: &str) -> Result<PathBuf, String> {
    let root = cwd.canonicalize().map_err(|error| format!("Cannot read {}: {error}", cwd.display()))?;
    let file = root.join(path);
    let parent = file.parent().and_then(|parent| parent.canonicalize().ok()).ok_or_else(|| format!("No folder for {path}"))?;
    let resolved = match file.canonicalize() {
        Ok(resolved) => resolved,
        Err(_) => parent.join(file.file_name().ok_or_else(|| format!("No file name in {path}"))?),
    };
    if !resolved.starts_with(&root) {
        return Err(format!("{path} is outside the session's folder."));
    }
    Ok(resolved)
}

#[derive(Default)]
pub struct Watches(Mutex<HashMap<PathBuf, WatchedFolder>>);

type Listeners = std::sync::Arc<Mutex<HashMap<(String, u32), tauri::ipc::Channel<()>>>>;

struct WatchedFolder {
    _watch: ade_core::file_watch::FileWatch,
    listeners: Listeners,
}

#[tauri::command]
pub fn watch_files(window: tauri::Window, store: State<Mutex<Store>>, watches: State<Watches>, id: String, token: u32, changed: tauri::ipc::Channel<()>) -> Result<(), String> {
    let path = cwd_of(&store, &id)?.canonicalize().map_err(|error| error.to_string())?;
    let mut folders = watches.0.lock().unwrap();
    let folder = folders.entry(path.clone()).or_insert_with(|| {
        let listeners = Listeners::default();
        let targets = listeners.clone();
        let watch = ade_core::file_watch::FileWatch::start(&path, move || {
            targets.lock().unwrap().retain(|_, channel| channel.send(()).is_ok());
        });
        WatchedFolder { _watch: watch, listeners }
    });
    folder.listeners.lock().unwrap().insert((window.label().to_owned(), token), changed);
    Ok(())
}

impl Watches {
    pub fn forget(&self, window: &str, token: Option<u32>) {
        self.0.lock().unwrap().retain(|_, folder| {
            let mut listeners = folder.listeners.lock().unwrap();
            listeners.retain(|(owner, id), _| owner != window || token.is_some_and(|token| token != *id));
            !listeners.is_empty()
        });
    }
}

#[tauri::command]
pub fn unwatch_files(window: tauri::Window, watches: State<Watches>, token: u32) {
    watches.forget(window.label(), Some(token));
}

#[cfg(test)]
mod tests {
    use super::{inside, write_editor_text};

    #[test]
    fn restoring_a_draft_preserves_a_file_recreated_after_the_confirmation() {
        let path = std::env::temp_dir().join(format!("ade-508-editor-{}", std::process::id()));
        assert!(write_editor_text(&path, "draft", Some("previous"), "my edit").is_err());
        assert!(!path.exists());
        write_editor_text(&path, "draft", None, "replacement").unwrap();
        assert!(write_editor_text(&path, "draft", None, "my edit").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "replacement");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_path_out_of_the_folder_is_refused() {
        let dir = std::env::temp_dir().join(format!("ade-inside-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.txt"), "a").unwrap();
        assert!(inside(&dir, "sub/a.txt").is_ok());
        assert!(inside(&dir, "sub/new.txt").is_ok());
        assert!(inside(&dir, "../outside.txt").is_err());
        assert!(inside(&dir, "/etc/hosts").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", dir.join("out")).unwrap();
            assert!(inside(&dir, "out/hosts").is_err());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
