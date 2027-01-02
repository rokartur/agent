//! The Files tab's commands (#508): a session folder's listing with its git status, and reading and saving one file.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::shell::State;
pub use ade_core::store::EditorDraft;
use ade_core::store::{self, EditorDrafts, Store};
use serde::{Deserialize, Serialize};

/// Past this a file does not open in the editor.
const EDITOR_LIMIT: u64 = 4 << 20;

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct FileListing {
    /// Relative to the session's folder, `/`-separated.
    pub paths: Vec<String>,
    /// Directories that have no matching file entry. Tree only, never open as files.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// Each changed path's `git status` letter: A, M, D, U (untracked) or ! (conflicted).
    pub changes: HashMap<String, String>,
    /// For the folder's watcher.
    #[serde(skip)]
    ignored: Vec<String>,
}

/// The listings of each session's folder: one runs and one waits at most. Whoever asks before the waiting one begins
/// shares it, so nobody gets a listing older than their question.
#[derive(Default)]
pub struct Listings(Mutex<HashMap<(String, PathBuf), Turns>>);

#[derive(Clone, Default)]
struct Turns {
    running: Arc<crate::shell::task::Mutex<()>>,
    waiting: Arc<async_lock::OnceCell<Result<FileListing, String>>>,
}

impl Listings {
    async fn list(&self, of: (String, PathBuf), read: impl FnOnce() -> Result<FileListing, String> + Send + 'static) -> Result<FileListing, String> {
        let turns = self.0.lock().unwrap().entry(of.clone()).or_default().clone();
        let listed = turns.waiting.get_or_init(|| async {
            let running = turns.running.lock_arc().await;
            self.0.lock().unwrap().entry(of).or_default().waiting = Arc::default();
            // The thread keeps the turn: a caller that goes away does not stop its Git.
            let read = move || {
                let _running = running;
                read()
            };
            crate::shell::task::spawn_blocking(read).await.unwrap_or_else(|error| Err(error.to_string()))
        });
        listed.await.clone()
    }
}

#[tauri::command]
pub async fn session_listing(store: State<'_, Mutex<Store>>, listings: State<'_, Listings>, watches: State<'_, Watches>, id: String) -> Result<FileListing, String> {
    let (cwd, drafts) = draft_location(&store, &id)?;
    let folder = cwd.clone();
    let read = move || {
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
        Ok(FileListing { paths, folders, changes, ignored: listing.by_rule })
    };
    let listing = listings.list((id, folder.clone()), read).await?;
    watches.ignore(&folder, &listing.ignored);
    Ok(listing)
}

/// The lines of session `id`'s files that hold `query`.
#[tauri::command]
pub async fn search_files(store: State<'_, Mutex<Store>>, id: String, query: String, matching: ade_core::files::Matching) -> Result<Vec<ade_core::files::Found>, String> {
    let cwd = cwd_of(&store, &id)?;
    crate::shell::task::spawn_blocking(move || ade_core::files::grep(&cwd, &query, matching)).await.map_err(|error| error.to_string())?
}

/// A session whose prompts or replies hold the searched words, with the first line that does.
#[derive(Debug, Serialize, specta::Type)]
pub struct SessionHit {
    pub id: String,
    pub line: String,
    /// The user wrote the line, not the agent.
    pub user: bool,
    /// When its message began, in milliseconds since the Unix epoch; 0 when unknown.
    pub at: u64,
}

/// The sessions whose prompts or replies hold `query`, case aside; a scan of every session log, and of the CLI's
/// journals for the sessions it serves.
#[tauri::command]
pub async fn search_sessions(store: State<'_, Mutex<Store>>, query: String) -> Result<Vec<SessionHit>, String> {
    let (search, journals) = {
        let store = store.lock().unwrap();
        (store.search.clone(), ade_core::cli_journal::all(&store.sessions()))
    };
    let hits = crate::shell::task::spawn_blocking(move || search.sessions(&journals, &query)).await.map_err(|error| error.to_string())?;
    Ok(hits.into_iter().map(|(id, said)| SessionHit { id, line: said.line, user: said.user, at: said.at }).collect())
}

#[tauri::command]
pub async fn file_blame(store: State<'_, Mutex<Store>>, id: String, path: String, line: u32) -> Result<Option<ade_core::files::Blame>, String> {
    let cwd = cwd_of(&store, &id)?;
    crate::shell::task::spawn_blocking(move || {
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

pub(crate) fn read_editor_text(file: &std::fs::File, path: &str) -> Result<String, String> {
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
    crate::shell::task::spawn_blocking(move || drafts.commit(&cwd, &path, expected.as_deref(), &text, revision.as_deref())).await.map_err(|error| error.to_string())?
}

pub(crate) fn write_editor_text(file: &Path, path: &str, expected: Option<&str>, text: &str) -> Result<(), String> {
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
    crate::shell::task::spawn_blocking(move || {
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
        let session = store.session(&id).ok_or_else(|| format!("no thread {id}"))?;
        (local_folder(&session)?, store.root.clone(), store.layers(&session.project))
    };
    crate::shell::task::spawn_blocking(move || {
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
        return Err("Invalid thread id".to_string());
    }
    let mut store = store.lock().unwrap();
    let session = store.session(id).ok_or_else(|| format!("no thread {id}"))?;
    let cwd = local_folder(&session)?;
    let drafts = if session.private { DraftLocation::Memory(store.private_editor_drafts(id)?) } else { DraftLocation::Disk(store.root.join("editor-drafts").join(format!("{id}.json"))) };
    Ok((cwd, drafts))
}

#[tauri::command]
pub async fn read_editor_draft(store: State<'_, Mutex<Store>>, id: String, path: String) -> Result<Option<EditorDraft>, String> {
    let (cwd, file) = draft_location(&store, &id)?;
    crate::shell::task::spawn_blocking(move || file.read(&cwd, &path)).await.map_err(|error| error.to_string())?
}

/// A stale save or discard from another window cannot erase a newer recovery copy.
#[tauri::command]
pub async fn save_editor_draft(store: State<'_, Mutex<Store>>, id: String, path: String, expected: Option<String>, text: Option<String>) -> Result<Option<String>, String> {
    let (cwd, file) = draft_location(&store, &id)?;
    crate::shell::task::spawn_blocking(move || file.save(&cwd, &path, expected.as_deref(), text)).await.map_err(|error| error.to_string())?
}

fn cwd_of(store: &State<'_, Mutex<Store>>, id: &str) -> Result<PathBuf, String> {
    local_folder(&store.lock().unwrap().session(id).ok_or_else(|| format!("no thread {id}"))?)
}

/// A session's remote path has no relationship to any local file with the same spelling.
pub(crate) fn local_folder(session: &store::SessionMeta) -> Result<PathBuf, String> {
    if session.remote_host().is_some() {
        return Err("remote-workspace: Open this file through the remote thread. Local files are unavailable here.".into());
    }
    Ok(PathBuf::from(&session.cwd))
}

/// `path` under `cwd`, refused when it leaves the folder (`..`, an absolute path, a symlink out).
pub(crate) fn inside(cwd: &Path, path: &str) -> Result<PathBuf, String> {
    if path.is_empty() || !Path::new(path).components().all(|part| matches!(part, std::path::Component::Normal(_))) {
        return Err(format!("{path} must be a relative file path inside the thread's folder."));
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
        return Err(format!("{path} is outside the thread's folder."));
    }
    Ok(resolved)
}

#[derive(Default)]
pub struct Watches(Mutex<HashMap<PathBuf, WatchedFolder>>);

type Listeners = Arc<Mutex<HashMap<(String, u32), crate::shell::Channel<bool>>>>;

struct WatchedFolder {
    watch: ade_core::file_watch::FileWatch,
    listeners: Listeners,
}

/// `changed` gets whether the listing may differ too, or only files git ignores.
#[tauri::command]
pub fn watch_files(window: crate::shell::Window, store: State<Mutex<Store>>, watches: State<Watches>, id: String, token: u32, changed: crate::shell::Channel<bool>) -> Result<(), String> {
    watches.listen(&cwd_of(&store, &id)?, window.label(), token, changed)
}

impl Watches {
    fn listen(&self, path: &Path, window: &str, token: u32, changed: crate::shell::Channel<bool>) -> Result<(), String> {
        let path = ade_core::workspace::canonicalize(path).map_err(|error| error.to_string())?;
        let mut folders = self.0.lock().unwrap();
        let folder = folders.entry(path.clone()).or_insert_with(|| {
            let listeners = Listeners::default();
            let targets = listeners.clone();
            let watch = ade_core::file_watch::FileWatch::start(&path, move |listed| {
                targets.lock().unwrap().retain(|_, channel| channel.send(listed).is_ok());
            });
            WatchedFolder { watch, listeners }
        });
        folder.listeners.lock().unwrap().insert((window.to_owned(), token), changed);
        Ok(())
    }

    fn ignore(&self, path: &Path, ignored: &[String]) {
        let Ok(path) = ade_core::workspace::canonicalize(path) else { return };
        if let Some(folder) = self.0.lock().unwrap().get(&path) {
            folder.watch.ignore(ignored.iter().map(|name| path.join(name)).collect());
        }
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
pub fn unwatch_files(window: crate::shell::Window, watches: State<Watches>, token: u32) {
    watches.forget(window.label(), Some(token));
}

#[cfg(test)]
mod tests {
    use super::{FileListing, Listings, copy_into, copy_new, replace_text, write_editor_text};
    use std::io::Write;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    #[test]
    fn listings_of_one_folder_take_turns_and_whoever_waits_shares_the_next() {
        let listings = Arc::new(Listings::default());
        let (begun, begins) = mpsc::channel();
        let (go, gate) = mpsc::channel::<()>();
        let gate = Arc::new(Mutex::new(gate));
        let ask = |folder: &str, name: &'static str| {
            let (listings, begun, gate) = (listings.clone(), begun.clone(), gate.clone());
            let of = ("s".to_string(), folder.into());
            let read = move || {
                begun.send(name).unwrap();
                let _ = gate.lock().unwrap().recv();
                Ok(FileListing { paths: vec![name.into()], folders: vec![], changes: Default::default(), ignored: vec![] })
            };
            crate::shell::task::spawn(async move { listings.list(of, read).await.unwrap().paths })
        };
        let soon = Duration::from_secs(10);
        let first = ask("/a", "first");
        assert_eq!(begins.recv_timeout(soon), Ok("first"));
        let waiting: Vec<_> = (0..20).map(|_| ask("/a", "second")).collect();
        assert!(begins.recv_timeout(Duration::from_millis(300)).is_err(), "nothing else begins while one runs");
        go.send(()).unwrap();
        assert_eq!(crate::shell::task::block_on(first).unwrap(), ["first"]);
        assert_eq!(begins.recv_timeout(soon), Ok("second"));
        let late = ask("/a", "third");
        let moved = ask("/b", "moved");
        go.send(()).unwrap();
        for one in waiting {
            assert_eq!(crate::shell::task::block_on(one).unwrap(), ["second"]);
        }
        for _ in 0..2 {
            go.send(()).unwrap();
        }
        assert_eq!(crate::shell::task::block_on(late).unwrap(), ["third"], "a listing that had begun does not answer a later question");
        assert_eq!(crate::shell::task::block_on(moved).unwrap(), ["moved"]);
        drop(begun);
        assert_eq!(begins.iter().count(), 2);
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
}
