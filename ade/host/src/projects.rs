//! The projects page's commands (#511): the projects the sidebar lists, and one project's overrides, through
//! `ade_core::projects`.

use std::sync::Mutex;

use crate::shell::{AppHandle, State};
use ade_core::projects::Form;
use ade_core::store::Store;
use serde::Serialize;

#[derive(Debug, Serialize, specta::Type)]
pub struct ProjectEntry {
    pub name: String,
    pub path: String,
    pub pinned: bool,
}

#[tauri::command]
pub fn projects(store: State<Mutex<Store>>, archived: Option<bool>) -> Vec<ProjectEntry> {
    let store = store.lock().unwrap();
    let pinned = store.settings(None).pinned_projects;
    let archived_paths: std::collections::HashSet<_> = store.projects().into_iter().filter(ade_core::projects::is_archived).map(|p| p.path).collect();
    ade_core::projects::named(&store)
        .into_iter()
        .filter(|(_, path)| archived_paths.contains(path) == archived.unwrap_or(false))
        .map(|(name, path)| ProjectEntry { name, pinned: pinned.contains(&path), path })
        .collect()
}

#[tauri::command]
pub fn set_project_archived(store: State<Mutex<Store>>, path: String, archived: bool) -> Result<bool, String> {
    ade_core::projects::set_archived(&mut store.lock().unwrap(), &path, archived)
}

/// What removing a project deletes.
#[derive(Debug, Serialize, specta::Type)]
pub struct ProjectThreads {
    /// Every thread, archived ones, side chats and subagents' among them.
    pub ids: Vec<String>,
    /// How many of them the user started, which is what they are told.
    pub count: u32,
}

#[tauri::command]
pub fn project_threads(store: State<Mutex<Store>>, path: String) -> ProjectThreads {
    let store = store.lock().unwrap();
    let ids = threads_of(&store, &path);
    let started = ids.iter().filter_map(|id| store.session(id)).filter(|meta| meta.parent.is_empty() && !meta.side).count();
    ProjectThreads { ids, count: started as u32 }
}

fn threads_of(store: &Store, path: &str) -> Vec<String> {
    store.sessions().into_iter().filter(|meta| meta.project() == path).map(|meta| meta.id).collect()
}

/// Deletes project `path` and its `threads`, the ones the user was told of. Nothing in its folder or in a worktree is
/// touched, and the providers keep their own sessions.
#[tauri::command]
pub async fn remove_project(app: AppHandle, path: String, threads: Vec<String>) -> Result<(), String> {
    crate::shell::task::spawn_blocking(move || {
        let store = app.state::<Mutex<Store>>();
        let mut store = store.lock().unwrap();
        removable(&store, &path, &threads)?;
        let sessions = app.state::<crate::ipc::Sessions>();
        threads.iter().for_each(|id| sessions.forget(id));
        let removed = remove(&mut store, &path, &threads);
        drop(store);
        crate::sidebar::listed(&app);
        removed
    })
    .await
    .map_err(|error| error.to_string())?
}

fn remove(store: &mut Store, path: &str, threads: &[String]) -> Result<(), String> {
    let gone: Vec<_> = threads.iter().filter_map(|id| store.session(id)).collect();
    store.delete_project(path, threads)?;
    let blobs = store.blobs();
    gone.iter().for_each(|meta| crate::sidebar::views::remove_attachments(&blobs, meta));
    Ok(())
}

fn removable(store: &Store, path: &str, threads: &[String]) -> Result<(), String> {
    let mut now = threads_of(store, path);
    let mut told = threads.to_vec();
    now.sort();
    told.sort();
    if now != told {
        return Err("The project's threads changed. Check them and try again.".into());
    }
    if now.iter().any(|id| store.is_busy(id)) {
        return Err("Stop the project's running threads first.".into());
    }
    Ok(())
}

/// The folders the user hid, also those only bots have.
#[tauri::command]
pub fn hidden_projects(store: State<Mutex<Store>>) -> Vec<String> {
    store.lock().unwrap().settings(None).hidden_projects
}

#[tauri::command]
pub fn project_form(store: State<Mutex<Store>>, path: String) -> Form {
    ade_core::projects::form(&store.lock().unwrap(), &path)
}

/// A subfolder of an unborn repository inherits its Git root but cannot create
/// a worktree yet. Let the user add the root itself, or commit and retry.
pub(super) fn check_parent(folder: &std::path::Path) -> Result<(), String> {
    let Some(existing) = folder.ancestors().find(|p| p.is_dir()) else { return Ok(()) };
    // The plain form: git and the message below cannot use the \\?\ path Windows gives.
    let actual = crate::tool_settings::canonical(existing);
    let Some(root) = actual.ancestors().find(|p| p.join(".git").exists()) else { return Ok(()) };
    if root == actual && existing == folder {
        return Ok(());
    }
    // Only this read trusts a repository of another owner, which git refuses otherwise, as every one on a WSL share is.
    // Git answers 1 for no commit. Without an answer (no git, a broken repository) the folder is still the user's to add.
    if ade_core::workspace::git_raw(root, &["-c", "safe.directory=*", "rev-parse", "--verify", "--quiet", "HEAD"]).is_ok_and(|output| output.status.code() == Some(1)) {
        return Err(format!("The parent repository at {} has no commits. Add that root folder or make its first commit, then try again.", root.display()));
    }
    Ok(())
}

/// Adds folder `path` as a project with no session; its path as stored, which the window then shows.
#[tauri::command]
pub async fn add_project(store: State<'_, Mutex<Store>>, path: String) -> Result<String, String> {
    // Not canonicalize: the path of a link's target would match no session's folder.
    let folder = std::path::Path::new(path.trim());
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(format!("{} is not a folder's full path", folder.display()));
    }
    let folder = folder.to_path_buf();
    let folder = crate::shell::task::spawn_blocking(move || {
        check_parent(&folder)?;
        let text = folder.to_string_lossy();
        let short = text.trim_end_matches(['/', '\\']);
        Ok::<String, String>(if short.is_empty() || short.ends_with(':') { text.into_owned() } else { short.to_owned() })
    })
    .await
    .map_err(|e| e.to_string())??;
    ade_core::projects::add(&mut store.lock().unwrap(), &folder)?;
    Ok(folder)
}

/// Writes project `path`'s name (`field` None) or the override of its field `field`; empty text removes it. Whether
/// anything was written.
#[tauri::command]
pub fn save_project_field(store: State<Mutex<Store>>, path: String, field: Option<u32>, text: String) -> Result<bool, String> {
    if field.is_some_and(|field| field as usize >= ade_core::projects::FIELDS.len()) {
        return Err(format!("No project field {field:?}"));
    }
    ade_core::projects::save(&mut store.lock().unwrap(), &path, field.map(|field| field as usize), &text)
}

#[derive(Debug, Serialize, specta::Type)]
pub struct Folders {
    pub attached: Vec<String>,
    pub detected: Vec<String>,
    pub proposed: Vec<String>,
    pub skipped: Vec<String>,
}

// VS Code writes JSONC. Exclude comments and trailing commas only outside
// string literals so a quoted path (including a UNC path) stays unchanged.
fn workspace_json(source: &str) -> Result<serde_json::Value, String> {
    let mut chars = source.trim_start_matches('\u{feff}').chars().peekable();
    let mut clean = String::new();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if quoted {
            clean.push(c);
            if c == '\\' {
                if let Some(escaped) = chars.next() {
                    clean.push(escaped);
                }
            } else if c == '"' {
                quoted = false;
            }
        } else if c == '/' && chars.peek() == Some(&'/') {
            for next in chars.by_ref() {
                if next == '\n' {
                    break;
                }
            }
            clean.push(' ');
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            loop {
                let next = chars.next().ok_or("Unclosed workspace comment.")?;
                if next == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
            clean.push(' ');
        } else {
            if matches!(c, ']' | '}') && clean.trim_end().ends_with(',') {
                clean.truncate(clean.trim_end().len() - 1);
            }
            quoted = c == '"';
            clean.push(c);
        }
    }
    serde_json::from_str(&clean).map_err(|error| error.to_string())
}

fn attached(root: &std::path::Path, folder: &std::path::Path) -> Result<String, String> {
    let path = ade_core::workspace::canonicalize(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    if !path.is_dir() || path.parent().is_none() || root.starts_with(&path) || path.join(".git").is_file() {
        return Err(format!("{} is unavailable, an ancestor, a submodule or a linked checkout.", path.display()));
    }
    path.to_str().map(String::from).ok_or_else(|| "The selected path is not UTF-8.".to_string())
}

fn inspect_folders(project: &str, previous: Vec<String>, preview: Option<String>, add: Option<Vec<String>>, remove: Option<String>) -> Result<Folders, String> {
    use std::{fs::File, io::Read, path::Path};
    let root = ade_core::workspace::canonicalize(project).map_err(|err| err.to_string())?;
    if !root.is_dir() {
        return Err("Choose an existing project.".into());
    }
    let mut result = Folders { attached: previous, detected: Vec::new(), proposed: Vec::new(), skipped: Vec::new() };
    if [preview.is_some(), add.is_some(), remove.is_some()].into_iter().filter(|v| *v).count() > 1 {
        return Err("Choose just one folder operation.".into());
    }
    if let Some(path) = remove {
        result.attached.retain(|entry| entry != &path);
        return Ok(result);
    }
    if let Some(paths) = add {
        if paths.len() > 128 {
            return Err("Attach at most 128 folders.".into());
        }
        for path in paths {
            if !Path::new(&path).is_absolute() {
                return Err("Choose an absolute folder path.".into());
            }
            let folder = attached(&root, Path::new(&path))?;
            if !result.attached.contains(&folder) {
                if result.attached.len() >= 128 {
                    return Err("Attach at most 128 folders.".into());
                }
                result.attached.push(folder);
            }
        }
        return Ok(result);
    }
    if let Some(file) = preview {
        let path = Path::new(&file);
        if !path.is_absolute() || path.extension().and_then(|ext| ext.to_str()) != Some("code-workspace") || !path.symlink_metadata().is_ok_and(|info| info.is_file()) {
            return Err("Choose a local .code-workspace file by absolute path.".into());
        }
        const LIMIT: u64 = 1024 * 1024;
        let mut source = String::new();
        File::open(path).and_then(|file| file.take(LIMIT + 1).read_to_string(&mut source)).map_err(|e| e.to_string())?;
        if source.len() as u64 > LIMIT {
            return Err("Workspace files must be at most 1 MiB.".into());
        }
        let doc = workspace_json(&source)?;
        let entries = doc["folders"].as_array().ok_or("Missing folders in workspace.")?;
        let base = path.parent().ok_or("Missing workspace parent.")?;
        for entry in entries {
            let Some(name) = entry["path"].as_str().filter(|p| !p.is_empty()) else {
                result.skipped.push("Missing local path".into());
                continue;
            };
            match attached(&root, &base.join(name)) {
                Ok(folder) if !result.attached.contains(&folder) && !result.proposed.contains(&folder) => {
                    if result.proposed.len() + result.attached.len() >= 128 {
                        result.skipped.push(folder);
                    } else {
                        result.proposed.push(folder);
                    }
                }
                Ok(_) => {}
                Err(error) => result.skipped.push(error),
            }
        }
    } else {
        result.detected = ade_core::workspace::plan::discover_repos(&root)?.into_iter().map(|repo| repo.path).collect();
    }
    Ok(result)
}

/// A preview never attaches paths. Only the exact selection the user reviewed is saved.
#[tauri::command]
pub async fn project_folders(store: State<'_, Mutex<Store>>, project: String, preview: Option<String>, add: Option<Vec<String>>, remove: Option<String>) -> Result<Folders, String> {
    let previous = |store: &Store| -> Result<Vec<String>, String> {
        let settings = store.layers(&project).project;
        let Some(paths) = settings.get("attachedFolders") else { return Ok(Vec::new()) };
        serde_json::from_value(paths.clone()).map_err(|error| error.to_string())
    };
    let before = previous(&store.lock().unwrap())?;
    let old = before.clone();
    let dir = project.clone();
    let result = crate::shell::task::spawn_blocking(move || inspect_folders(&dir, old, preview, add, remove)).await.map_err(|e| e.to_string())??;
    if result.attached != before {
        let mut store = store.lock().unwrap();
        if previous(&store)? != before {
            return Err("Attached folders changed. Reload the list and try again.".into());
        }
        if store.locked(&["attachedFolders"]) {
            return Err(store.policy.manages("project folders"));
        }
        let mut record = store.project(&project).unwrap_or_else(|| ade_core::store::Project { path: project.clone(), ..Default::default() });
        let mut past: Vec<String> = record.settings.get("previousAttachedFolders").cloned().map(serde_json::from_value).transpose().map_err(|e| e.to_string())?.unwrap_or_default();
        for path in before {
            if !result.attached.contains(&path) && !past.contains(&path) {
                past.push(path);
            }
        }
        record.settings["attachedFolders"] = serde_json::json!(result.attached);
        record.settings["previousAttachedFolders"] = serde_json::json!(past);
        store.save_project(record)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::store::SessionMeta;

    #[test]
    fn a_project_goes_with_exactly_the_threads_the_user_was_told_of_and_its_folder_stays() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("app");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.to_string_lossy().into_owned();
        let mut store = Store::open(&home.path().join("store")).unwrap();
        ade_core::projects::add(&mut store, &path).unwrap();
        store.change_settings(None, |settings| settings.pinned_projects.push(path.clone())).unwrap();
        for id in ["one", "two"] {
            store.save_session(SessionMeta { id: id.into(), cwd: path.clone(), archived: id == "two", ..SessionMeta::default() }).unwrap();
        }
        assert!(removable(&store, &path, &["one".into()]).is_err(), "the archived one was not told of");
        let threads = threads_of(&store, &path);
        store.set_running("one", true);
        assert!(removable(&store, &path, &threads).is_err(), "a running thread is not cut off");
        store.set_running("one", false);
        store.set_awaiting(["one".to_owned()].into());
        assert!(removable(&store, &path, &threads).is_err(), "nor is a build its agent waits on");
        store.set_awaiting(Default::default());
        removable(&store, &path, &threads).unwrap();
        remove(&mut store, &path, &threads).unwrap();
        assert!(!store.session_log("one").exists());
        drop(store);
        let store = Store::open(&home.path().join("store")).unwrap();
        assert_eq!((ade_core::projects::named(&store), store.settings(None).pinned_projects), (vec![], vec![]));
        assert!(folder.is_dir());
    }
}
