//! The Files tab's commands (#508): a session folder's listing with its git status, and reading and saving one file.

use std::collections::HashMap;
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

/// The text of `path` in session `id`'s folder.
#[tauri::command]
pub async fn read_text_file(store: State<'_, Mutex<Store>>, id: String, path: String) -> Result<String, String> {
    let file = inside(&cwd_of(&store, &id)?, &path)?;
    let size = std::fs::metadata(&file).map_err(|error| format!("Cannot open {path}: {error}"))?.len();
    if size > EDITOR_LIMIT {
        return Err(format!("{path} is over 4 MiB, too large to edit here."));
    }
    std::fs::read_to_string(&file).map_err(|error| format!("Cannot open {path}: {error}"))
}

/// Writes `text` to `path` unless the disk no longer holds `expected`, what the editor last read or wrote: then the
/// file changed under it, and the error says so.
#[tauri::command]
pub async fn write_text_file(store: State<'_, Mutex<Store>>, id: String, path: String, expected: String, text: String) -> Result<(), String> {
    let file = inside(&cwd_of(&store, &id)?, &path)?;
    match std::fs::read_to_string(&file) {
        Ok(disk) if disk != expected => return Err(format!("{path} changed on disk.")),
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(format!("Cannot read {path}: {error}")),
        _ => {}
    }
    std::fs::write(&file, text).map_err(|error| format!("Cannot save {path}: {error}"))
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

#[cfg(test)]
mod tests {
    use super::inside;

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
