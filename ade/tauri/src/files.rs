//! The Files tab's commands (#508): a session folder's listing with its git status, and reading and saving one file.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub use ade_core::store::EditorDraft;
use ade_core::store::{self, EditorDrafts, Store};
use serde::{Deserialize, Serialize};
use tauri::State;

/// Past this a file does not open in the editor (the gpui ADE's `EDITOR_LIMIT`).
const EDITOR_LIMIT: u64 = 4 << 20;

#[derive(Debug, Serialize, specta::Type)]
pub struct FileListing {
    /// Relative to the session's folder, `/`-separated.
    pub paths: Vec<String>,
    /// Directories that have no matching file entry. Tree only, never open as files.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// Each changed path's `git status` letter: A, M, D, U (untracked) or ! (conflicted).
    pub changes: HashMap<String, String>,
}

#[tauri::command]
pub async fn session_listing(store: State<'_, Mutex<Store>>, id: String) -> Result<FileListing, String> {
    let (cwd, drafts) = draft_location(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let listing = ade_core::files::read(&cwd)?;
        let folders = ade_core::files::extra_folders(&cwd, &listing);
        let mut paths = listing.paths;
        let mut changes: HashMap<_, _> = listing.changes.into_iter().map(|(path, change)| (path, change.letter().to_string())).collect();
        // A deleted file must still be reachable after a restart if its draft survived.
        if let Ok(names) = drafts.paths(&cwd) {
            for path in names {
                if !paths.contains(&path) && inside(&cwd, &path).is_ok_and(|file| !file.exists()) {
                    paths.push(path.clone());
                    changes.insert(path, "D".to_string());
                }
            }
        }
        Ok(FileListing { paths, folders, changes })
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

/// The sessions whose prompts or replies hold `query`, case aside; a scan of every session log, and of the CLI's
/// journals for the sessions it serves.
#[tauri::command]
pub async fn search_sessions(store: State<'_, Mutex<Store>>, query: String) -> Result<Vec<SessionHit>, String> {
    let (root, journals) = {
        let store = store.lock().unwrap();
        (store.root.clone(), ade_core::cli_journal::all(&store.sessions()))
    };
    let hits = tauri::async_runtime::spawn_blocking(move || ade_core::store::search_sessions(&root, &journals, &query)).await.map_err(|error| error.to_string())?;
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
    let handle = match std::fs::File::open(&file) {
        Ok(handle) => handle,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Cannot open {path}: {error}")),
    };
    read_editor_text(&handle, &path).map(Some)
}

fn read_editor_text(file: &std::fs::File, path: &str) -> Result<String, String> {
    let mut text = String::new();
    file.take(EDITOR_LIMIT + 1).read_to_string(&mut text).map_err(|error| format!("Cannot read {path}: {error}"))?;
    if text.len() as u64 > EDITOR_LIMIT {
        return Err(format!("{path} is over 4 MiB, too large to edit here."));
    }
    Ok(text)
}

/// A missing expectation means the user chose to restore a deleted file. Exclusive creation preserves any replacement.
#[tauri::command]
pub async fn write_text_file(store: State<'_, Mutex<Store>>, id: String, path: String, expected: Option<String>, text: String, revision: Option<String>) -> Result<(), String> {
    let (cwd, drafts) = draft_location(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || drafts.commit(&cwd, &path, expected.as_deref(), &text, revision.as_deref())).await.map_err(|error| error.to_string())?
}

fn write_editor_text(file: &Path, path: &str, expected: Option<&str>, text: &str) -> Result<(), String> {
    if text.len() as u64 > EDITOR_LIMIT {
        return Err(format!("{path} is over 4 MiB. Shorten it before saving."));
    }
    replace_text(file, path, expected, |handle| handle.write_all(text.as_bytes()))
}

/// Stage the complete edit beside the original, then verify the on-disk version.
/// A failed write never leaves a half-written worktree file.
fn replace_text(file: &Path, path: &str, expected: Option<&str>, write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>) -> Result<(), String> {
    let parent = file.parent().ok_or_else(|| format!("No folder for {path}"))?;
    let failed = |error| format!("Cannot save {path}: {error}. The file is unchanged. Check available space and permissions, then retry.");
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(failed)?;
    write(temp.as_file_mut()).map_err(failed)?;
    if let Some(expected) = expected {
        let handle = std::fs::OpenOptions::new().read(true).write(true).open(file).map_err(failed)?;
        let _lock = store::exclusive(&handle, Path::new(path))?;
        let metadata = handle.metadata().map_err(failed)?;
        temp.as_file().set_permissions(metadata.permissions()).map_err(failed)?;
        temp.as_file().sync_all().map_err(failed)?;
        if read_editor_text(&handle, path)? != expected || store::current_file_len(&handle, file).map_err(failed)? != Some(metadata.len()) {
            return Err(format!("{path} changed on disk."));
        }
        #[cfg(windows)]
        {
            // Keep the original locked. Unlike tempfile's MoveFileExW, std retries with
            // POSIX rename semantics when the destination is open. Clear the temporary
            // attribute before publishing, and remove the staged file on failure.
            let staged = temp.into_temp_path().keep().map_err(|error| failed(error.error))?;
            if let Err(error) = std::fs::rename(&staged, file) {
                let _ = std::fs::remove_file(staged);
                return Err(failed(error));
            }
        }
        #[cfg(not(windows))]
        temp.persist(file).map_err(|error| failed(error.error))?;
    } else {
        temp.as_file().sync_all().map_err(failed)?;
        temp.persist_noclobber(file).map_err(|error| failed(error.error))?;
    }
    Ok(())
}

/// Copies what the system dropped on the tree into `folder` of the session's folder, empty for the folder itself.
/// Returns the names it left out: those already there, and links.
#[tauri::command]
pub async fn import_files(store: State<'_, Mutex<Store>>, id: String, folder: String, sources: Vec<PathBuf>) -> Result<Vec<String>, String> {
    let cwd = cwd_of(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let target = if folder.is_empty() { ade_core::workspace::canonicalize(&cwd).map_err(|error| format!("Cannot read {}: {error}", cwd.display()))? } else { inside(&cwd, &folder)? };
        copy_into(&target, &sources)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Merges into folders already in `target`, never over a file and never through a link on either side.
fn copy_into(target: &Path, sources: &[PathBuf]) -> Result<Vec<String>, String> {
    let mut pending = Vec::new();
    for source in sources {
        let name = source.file_name().ok_or_else(|| format!("Cannot copy {}.", source.display()))?;
        if ade_core::workspace::canonicalize(source).is_ok_and(|real| target.starts_with(real)) {
            return Err(format!("Cannot copy {} into itself.", source.display()));
        }
        pending.push((source.clone(), target.join(name)));
    }
    let mut left_out = Vec::new();
    while let Some((from, to)) = pending.pop() {
        let failed = |error: std::io::Error| format!("Cannot copy {}: {error}", from.display());
        let kind = from.symlink_metadata().map_err(failed)?.file_type();
        let there = to.symlink_metadata().ok();
        let copied = if kind.is_dir() && there.as_ref().is_none_or(|there| there.is_dir()) {
            if there.is_none() {
                std::fs::create_dir(&to).map_err(failed)?;
            }
            for entry in std::fs::read_dir(&from).map_err(failed)? {
                let entry = entry.map_err(failed)?;
                pending.push((entry.path(), to.join(entry.file_name())));
            }
            true
        } else if kind.is_file() && there.is_none() {
            copy_new(&from, &to).map_err(failed)?
        } else {
            false
        };
        if !copied {
            left_out.push(to.strip_prefix(target).expect("a path under the target").display().to_string());
        }
    }
    left_out.sort();
    Ok(left_out)
}

/// False when `to` appeared meanwhile. A copy cut short leaves nothing under that name.
fn copy_new(from: &Path, to: &Path) -> std::io::Result<bool> {
    let parent = to.parent().expect("a path under the target");
    let staged = tempfile::Builder::new().make_in(parent, |path| std::fs::copy(from, path))?;
    match staged.persist_noclobber(to) {
        Ok(_) => Ok(true),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.error),
    }
}

/// Runs `format` of the project's `agent.json` on `path`, once the user approved its text. False when there is none.
#[tauri::command]
pub async fn format_file(store: State<'_, Mutex<Store>>, id: String, path: String) -> Result<bool, String> {
    let (cwd, root, layers) = {
        let store = store.lock().unwrap();
        let session = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        (local_folder(&session)?, store.root.clone(), store.layers(&session.project))
    };
    tauri::async_runtime::spawn_blocking(move || {
        let file = inside(&cwd, &path)?;
        let repo = ade_core::workspace::repo_of(&cwd).unwrap_or_else(|_| cwd.clone());
        let command = ade_core::workspace::ProjectFile::read(&repo, &layers)?.format;
        if command.is_empty() {
            return Ok(false);
        }
        if !ade_core::workspace::approved(&root, &repo, &command)? {
            return Err(format!("Format on save did not run: approve `{command}` in Settings, Projects, Project scripts."));
        }
        let mut shell = std::process::Command::new("sh");
        shell.arg("-c").arg(format!("{command} \"$1\"")).arg("format").arg(&file).current_dir(&cwd);
        let output = ade_core::workspace::run(shell, None, std::time::Duration::from_secs(60))?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            return Err(format!("`{command}` failed: {}", said.lines().last().unwrap_or("no output")));
        }
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

enum DraftLocation {
    Memory(store::PrivateEditorDrafts),
    Disk(PathBuf),
}

impl DraftLocation {
    fn with_folders<T>(&self, read: impl FnOnce(&EditorDrafts) -> Result<T, String>) -> Result<T, String> {
        match self {
            Self::Memory(index) => read(&index.lock().unwrap()),
            Self::Disk(file) => read(&Drafts::load(file)?.folders),
        }
    }

    fn paths(&self, cwd: &Path) -> Result<Vec<String>, String> {
        self.with_folders(|folders| Ok(folders.get(cwd).into_iter().flat_map(|entries| entries.keys().cloned()).collect()))
    }

    fn read(&self, cwd: &Path, path: &str) -> Result<Option<EditorDraft>, String> {
        inside(cwd, path)?;
        self.with_folders(|folders| Ok(folders.get(cwd).and_then(|entries| entries.get(path)).cloned()))
    }

    fn save(&self, cwd: &Path, path: &str, expected: Option<&str>, text: Option<String>) -> Result<Option<String>, String> {
        match self {
            Self::Memory(index) => {
                inside(cwd, path)?;
                Drafts::update(&mut index.lock().unwrap(), cwd, path, expected, text)
            }
            Self::Disk(file) => Drafts::save(file, cwd, path, expected, text),
        }
    }

    /// Keep the recovery revision stable through the final replacement. A second
    /// tab may have replaced the draft without changing the worktree file yet.
    fn commit(&self, cwd: &Path, path: &str, expected: Option<&str>, text: &str, revision: Option<&str>) -> Result<(), String> {
        let file = inside(cwd, path)?;
        let _guard = match self {
            Self::Disk(drafts) => Some(Drafts::lock(drafts)?),
            Self::Memory(_) => None,
        };
        self.with_folders(|folders| {
            Drafts::check(folders, cwd, path, revision)?;
            write_editor_text(&file, path, expected, text)
        })
    }
}

/// One private document per session. A session can move to a new worktree,
/// so the same relative file name in two folders must never share a draft.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Drafts {
    version: u32,
    folders: EditorDrafts,
}

impl Drafts {
    fn load(file: &Path) -> Result<Self, String> {
        let index = store::read_json(file)?.unwrap_or_else(|| Self { version: 1, folders: EditorDrafts::new() });
        if index.version != 1 {
            return Err("A newer version of Agent saved these drafts. Open them with that version. No drafts were changed.".to_string());
        }
        Ok(index)
    }

    fn lock(file: &Path) -> Result<store::EditGuard, String> {
        let parent = file.parent().ok_or("Missing editor draft directory")?;
        std::fs::create_dir_all(parent).map_err(|error| format!("Cannot create the editor draft directory: {error}"))?;
        store::edit_guard(file)
    }

    fn save(file: &Path, cwd: &Path, path: &str, expected: Option<&str>, text: Option<String>) -> Result<Option<String>, String> {
        inside(cwd, path)?;
        let _guard = Self::lock(file)?;
        let mut index = Self::load(file)?;
        let revision = Self::update(&mut index.folders, cwd, path, expected, text)?;
        store::write_json(file, &serde_json::to_value(index).map_err(|error| error.to_string())?)?;
        Ok(revision)
    }

    fn check(folders: &EditorDrafts, cwd: &Path, path: &str, expected: Option<&str>) -> Result<(), String> {
        if folders.get(cwd).and_then(|entries| entries.get(path)).map(|draft| draft.revision.as_str()) != expected {
            return Err(format!("Another window changed the draft of {path}. Copy your edits before reopening the file."));
        }
        Ok(())
    }

    fn update(folders: &mut EditorDrafts, cwd: &Path, path: &str, expected: Option<&str>, text: Option<String>) -> Result<Option<String>, String> {
        Self::check(folders, cwd, path, expected)?;
        let entries = folders.entry(cwd.to_owned()).or_default();
        let revision = if let Some(text) = text {
            if text.len() as u64 > EDITOR_LIMIT {
                return Err("Draft exceeds 4 MiB. Shorten it before saving.".to_string());
            }
            let revision = crate::ipc::new_id();
            entries.insert(path.into(), EditorDraft { text, revision: revision.clone() });
            Some(revision)
        } else {
            entries.remove(path);
            if entries.is_empty() {
                folders.remove(cwd);
            }
            None
        };
        Ok(revision)
    }
}

fn draft_location(store: &Mutex<Store>, id: &str) -> Result<(PathBuf, DraftLocation), String> {
    if id.is_empty() || id.contains(['/', '\\']) || matches!(id, "." | "..") {
        return Err("Invalid session id".to_string());
    }
    let mut store = store.lock().unwrap();
    let session = store.session(id).ok_or_else(|| format!("no session {id}"))?;
    let cwd = local_folder(&session)?;
    let drafts = if session.private { DraftLocation::Memory(store.private_editor_drafts(id)?) } else { DraftLocation::Disk(store.root.join("editor-drafts").join(format!("{id}.json"))) };
    Ok((cwd, drafts))
}

#[tauri::command]
pub async fn read_editor_draft(store: State<'_, Mutex<Store>>, id: String, path: String) -> Result<Option<EditorDraft>, String> {
    let (cwd, file) = draft_location(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || file.read(&cwd, &path)).await.map_err(|error| error.to_string())?
}

/// A stale save or discard from another window cannot erase a newer recovery copy.
#[tauri::command]
pub async fn save_editor_draft(store: State<'_, Mutex<Store>>, id: String, path: String, expected: Option<String>, text: Option<String>) -> Result<Option<String>, String> {
    let (cwd, file) = draft_location(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || file.save(&cwd, &path, expected.as_deref(), text)).await.map_err(|error| error.to_string())?
}

fn cwd_of(store: &State<'_, Mutex<Store>>, id: &str) -> Result<PathBuf, String> {
    local_folder(&store.lock().unwrap().session(id).ok_or_else(|| format!("no session {id}"))?)
}

/// A session's remote path has no relationship to any local file with the same spelling.
pub(crate) fn local_folder(session: &store::SessionMeta) -> Result<PathBuf, String> {
    if session.remote_host().is_some() {
        return Err("remote-workspace: Open this file through the remote session. Local files are unavailable here.".into());
    }
    Ok(PathBuf::from(&session.cwd))
}

/// `path` under `cwd`, refused when it leaves the folder (`..`, an absolute path, a symlink out).
pub(crate) fn inside(cwd: &Path, path: &str) -> Result<PathBuf, String> {
    if path.is_empty() || !Path::new(path).components().all(|part| matches!(part, std::path::Component::Normal(_))) {
        return Err(format!("{path} must be a relative file path inside the session's folder."));
    }
    let root = ade_core::workspace::canonicalize(cwd).map_err(|error| format!("Cannot read {}: {error}", cwd.display()))?;
    let file = root.join(path);
    let parent = file.parent().and_then(|parent| ade_core::workspace::canonicalize(parent).ok()).ok_or_else(|| format!("No folder for {path}"))?;
    let resolved = match ade_core::workspace::canonicalize(&file) {
        Ok(resolved) => resolved,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !file.is_symlink() => parent.join(file.file_name().ok_or_else(|| format!("No file name in {path}"))?),
        Err(error) => return Err(format!("Cannot resolve {path}: {error}")),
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
    watches.listen(&cwd_of(&store, &id)?, window.label(), token, changed)
}

impl Watches {
    fn listen(&self, path: &Path, window: &str, token: u32, changed: tauri::ipc::Channel<()>) -> Result<(), String> {
        let path = ade_core::workspace::canonicalize(path).map_err(|error| error.to_string())?;
        let mut folders = self.0.lock().unwrap();
        let folder = folders.entry(path.clone()).or_insert_with(|| {
            let listeners = Listeners::default();
            let targets = listeners.clone();
            let watch = ade_core::file_watch::FileWatch::start(&path, move || {
                targets.lock().unwrap().retain(|_, channel| channel.send(()).is_ok());
            });
            WatchedFolder { _watch: watch, listeners }
        });
        folder.listeners.lock().unwrap().insert((window.to_owned(), token), changed);
        Ok(())
    }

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
    use super::{Drafts, Watches, copy_into, copy_new, draft_location, inside, replace_text, write_editor_text};
    use std::io::Write;

    #[test]
    fn a_remote_workspace_never_opens_a_matching_local_directory_or_draft() {
        use ade_core::store::{SessionMeta, Store};
        let home = tempfile::tempdir().unwrap();
        let repo = home.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        std::fs::write(repo.join("notes.txt"), "local only").unwrap();
        let root = home.path().join("app");
        let store = std::sync::Mutex::new(Store::open(&root).unwrap());
        let cwd = repo.to_string_lossy().to_string();
        let meta = SessionMeta {
            id: "elsewhere".into(),
            cwd: cwd.clone(),
            project: cwd.clone(),
            agent_session: "test".into(),
            command: vec!["agent".into(), "serve".into(), "--on".into(), "remote-test".into()],
            extra: serde_json::Map::from_iter([("remote_cwd".into(), serde_json::Value::from(cwd))]),
            ..SessionMeta::default()
        };
        store.lock().unwrap().save_session(meta.clone()).unwrap();
        assert!(super::local_folder(&meta).is_err());
        assert!(draft_location(&store, &meta.id).is_err());
        let mut connecting = meta;
        connecting.extra.remove("remote_cwd");
        store.lock().unwrap().save_session(connecting.clone()).unwrap();
        assert!(super::local_folder(&connecting).is_err());
        assert!(draft_location(&store, &connecting.id).is_err());
        connecting.command.pop();
        connecting.command.push("local".into());
        assert_eq!(super::local_folder(&connecting).unwrap(), repo);
        assert!(!root.join("editor-drafts").exists());
        assert_eq!(std::fs::read(repo.join("notes.txt")).unwrap(), b"local only");
    }

    #[test]
    fn windows_share_one_folder_watch_and_release_it_after_the_last_subscription() {
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir().unwrap();
        let watches = Watches::default();
        let channel = || tauri::ipc::Channel::new(|_| Ok(()));
        watches.listen(dir.path(), "main", 1, channel()).unwrap();
        let listeners = {
            let folders = watches.0.lock().unwrap();
            std::sync::Arc::downgrade(&folders.values().next().unwrap().listeners)
        };
        let count = || {
            assert_eq!(watches.0.lock().unwrap().len(), 1);
            listeners.upgrade().unwrap().lock().unwrap().len()
        };
        for token in 2..32 {
            watches.listen(&dir.path().join("."), "detached", 1, channel()).unwrap();
            watches.listen(dir.path(), "detached", token, channel()).unwrap();
            watches.listen(dir.path(), "detached", token, channel()).unwrap();
            assert_eq!(count(), 3);
            watches.forget("detached", Some(token));
            assert_eq!(count(), 2);
            watches.forget("detached", None);
            assert_eq!(count(), 1);
        }
        watches.forget("main", Some(1));
        assert!(watches.0.lock().unwrap().is_empty());
        let deadline = Instant::now() + Duration::from_secs(3);
        while listeners.upgrade().is_some() {
            assert!(Instant::now() < deadline, "file watcher retained the callback after the last window closed");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_full_device_or_external_edit_during_save_never_truncates_the_worktree_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes");
        std::fs::write(&file, "original").unwrap();
        let result = replace_text(&file, "notes", Some("original"), |handle| {
            handle.write_all(b"partial edit")?;
            Err(std::io::ErrorKind::StorageFull.into())
        });
        assert!(result.unwrap_err().contains("file is unchanged"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "original");
        let result = replace_text(&file, "notes", Some("original"), |handle| {
            std::fs::write(&file, "external")?;
            handle.write_all(b"my edit")
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "external");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_private_editor_hides_durable_copies_and_never_uses_their_file_or_lock() {
        use ade_core::store::{SessionMeta, Store};

        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("repo");
        std::fs::create_dir(&cwd).unwrap();
        let root = dir.path().join("data");
        let store = std::sync::Mutex::new(Store::open(&root).unwrap());
        let original = SessionMeta { id: "sample".into(), cwd: cwd.to_string_lossy().into(), ..SessionMeta::default() };
        let private = SessionMeta { command: vec!["agent".into(), "serve".into(), "--no-session".into()], ..original.clone() };
        let folder = root.join("editor-drafts");
        let path = cwd.join("notes");
        std::fs::write(&path, "original").unwrap();
        store.lock().unwrap().save_session(private.clone()).unwrap();
        let (_, temporary) = draft_location(&store, "sample").unwrap();
        let rev = temporary.save(&cwd, "notes", None, Some("previous draft".into())).unwrap();
        let (_, second) = draft_location(&store, "sample").unwrap();
        let next = second.save(&cwd, "notes", rev.as_deref(), Some("latest".into())).unwrap();
        assert!(temporary.commit(&cwd, "notes", Some("original"), "stale", rev.as_deref()).is_err());
        assert!(temporary.save(&cwd, "notes", rev.as_deref(), None).is_err());
        assert!(temporary.save(&cwd, "../notes", None, Some("outside".into())).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
        assert_eq!(second.read(&cwd, "notes").unwrap().unwrap().text, "latest");
        assert_eq!(second.paths(&cwd).unwrap(), ["notes"]);
        assert!(!folder.exists());
        second.commit(&cwd, "notes", Some("original"), "latest", next.as_deref()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "latest");
        assert!(!folder.exists());
        store.lock().unwrap().delete_session("sample").unwrap();
        assert!(draft_location(&store, "sample").is_err());
        store.lock().unwrap().save_session(original).unwrap();
        let (_, saved) = draft_location(&store, "sample").unwrap();
        saved.save(&cwd, "notes", None, Some("durable".into())).unwrap();
        let bytes = std::fs::read(folder.join("sample.json")).unwrap();
        store.lock().unwrap().save_session(private).unwrap();
        let (_, temporary) = draft_location(&store, "sample").unwrap();
        assert!(temporary.paths(&cwd).unwrap().is_empty());
        assert!(temporary.read(&cwd, "notes").unwrap().is_none());
        temporary.save(&cwd, "notes", None, Some("new temporary".into())).unwrap();
        store.lock().unwrap().delete_session("sample").unwrap();
        let (_, restored) = draft_location(&store, "sample").unwrap();
        assert_eq!(restored.read(&cwd, "notes").unwrap().unwrap().text, "durable");
        assert_eq!(std::fs::read(folder.join("sample.json")).unwrap(), bytes);
    }

    #[test]
    fn draft_recovery_is_scoped_to_the_worktree_and_rejects_stale_saves_and_discards() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("drafts.json");
        let [first, second] = ["first", "second"].map(|name| dir.path().join(name));
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let rev = Drafts::save(&file, &first, "notes", None, Some("before".into())).unwrap();
        let next = Drafts::save(&file, &first, "notes", rev.as_deref(), Some("after".into())).unwrap();
        assert!(Drafts::save(&file, &first, "notes", rev.as_deref(), Some("stale".into())).is_err());
        assert!(Drafts::save(&file, &first, "notes", rev.as_deref(), None).is_err());
        assert!(Drafts::save(&file, &first, "../notes", None, Some("outside".into())).is_err());
        Drafts::save(&file, &second, "notes", None, Some("another folder".into())).unwrap();
        let drafts = Drafts::load(&file).unwrap();
        assert_eq!(drafts.folders[&first]["notes"].text, "after");
        assert_eq!(drafts.folders[&second]["notes"].text, "another folder");
        assert!(!first.join("notes").exists() && !second.join("notes").exists());
        Drafts::save(&file, &first, "notes", next.as_deref(), None).unwrap();
        assert!(!Drafts::load(&file).unwrap().folders.contains_key(&first));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
        }
        let future = br#"{"version":42,"folders":{}}"#;
        std::fs::write(&file, future).unwrap();
        assert!(Drafts::save(&file, &first, "notes", None, Some("unsupported".into())).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), future);
    }

    #[test]
    fn a_busy_editor_file_preserves_both_the_original_and_its_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes");
        std::fs::write(&path, "original").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o750)).unwrap();
        }
        let handle = std::fs::File::open(&path).unwrap();
        let lock = ade_core::store::exclusive(&handle, &path).unwrap();
        assert!(write_editor_text(&path, "notes", Some("original"), "mine").is_err());
        drop(lock);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
        write_editor_text(&path, "notes", Some("original"), "mine").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o750);
        }
    }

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
    fn dropped_files_merge_into_a_folder_without_replacing_or_following_anything() {
        let dir = tempfile::tempdir().unwrap();
        let home = ade_core::workspace::canonicalize(dir.path()).unwrap();
        let [from, project, outside] = ["from/docs", "project", "outside"].map(|name| home.join(name));
        std::fs::create_dir_all(from.join("deep/empty")).unwrap();
        std::fs::create_dir_all(from.join("linked")).unwrap();
        std::fs::create_dir_all(project.join("docs")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(from.join("deep/new.txt"), "new").unwrap();
        std::fs::write(from.join("taken.txt"), "dropped").unwrap();
        std::fs::write(from.join("linked/a.txt"), "a").unwrap();
        std::fs::write(project.join("docs/taken.txt"), "mine").unwrap();
        std::fs::write(outside.join("secret"), "secret").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, from.join("way-out")).unwrap();
            std::os::unix::fs::symlink(&outside, project.join("docs/linked")).unwrap();
        }
        let left_out = copy_into(&project, std::slice::from_ref(&from)).unwrap();
        let expected: &[&str] = if cfg!(unix) { &["docs/linked", "docs/taken.txt", "docs/way-out"] } else { &[r"docs\taken.txt"] };
        assert_eq!(left_out, expected);
        assert_eq!(std::fs::read_to_string(project.join("docs/taken.txt")).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(project.join("docs/deep/new.txt")).unwrap(), "new");
        assert!(project.join("docs/deep/empty").is_dir());
        assert!(!project.join("docs/way-out").exists());
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);

        assert!(copy_into(&from.join("deep"), std::slice::from_ref(&from)).unwrap_err().contains("into itself"));
        assert!(!copy_new(&from.join("taken.txt"), &project.join("docs/taken.txt")).unwrap());
        assert_eq!(std::fs::read_to_string(project.join("docs/taken.txt")).unwrap(), "mine");
        assert_eq!(std::fs::read_dir(project.join("docs")).unwrap().count(), 3);
    }

    #[test]
    fn a_path_out_of_the_folder_is_refused() {
        let dir = std::env::temp_dir().join(format!("ade-inside-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.txt"), "a").unwrap();
        assert!(inside(&dir, "sub/a.txt").is_ok());
        assert!(inside(&dir, "sub/new.txt").is_ok());
        assert!(inside(&dir, "").is_err());
        assert!(inside(&dir, "sub/../other.txt").is_err());
        assert!(inside(&dir, dir.join("sub/a.txt").to_str().unwrap()).is_err());
        assert!(inside(&dir, "../outside.txt").is_err());
        assert!(inside(&dir, "/etc/hosts").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", dir.join("out")).unwrap();
            assert!(inside(&dir, "out/hosts").is_err());
            std::os::unix::fs::symlink("missing/file", dir.join("unresolved")).unwrap();
            assert!(inside(&dir, "unresolved").is_err());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
