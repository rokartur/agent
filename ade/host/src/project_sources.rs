//! Add project's sources, after T3 Code's palette: browse folders and add one, create a new project, clone a Git URL
//! or a GitHub repository. Every source registers the project in `ade_core::projects` and nothing else: trust, setup
//! scripts and sessions stay with the window that opens it. The work is in the submodules; these are the commands.

mod browse;
pub mod clone;
mod create;
mod github;
mod paths;
pub(crate) mod run;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::shell::{AppHandle, State};
use ade_core::store::Store;
use serde::Serialize;

pub use browse::{BrowseEntry, Listing};
pub use clone::{Snapshot as CloneSnapshot, clone_block_reason};
pub use github::{GithubRepository, GithubStatus};

/// What the palette needs before it asks anything: where `~` is and where new projects go.
#[derive(Debug, Serialize, specta::Type)]
pub struct SourcesInfo {
    pub home: String,
    pub projects_root: String,
    pub add_project_base_directory: Option<String>,
    pub ghq_clone_layout: bool,
    /// `macos`, `windows` or `linux`.
    pub platform: String,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct AddedFolder {
    /// The project's path as stored.
    pub path: String,
    /// The folder was made because it was missing.
    pub created: bool,
    /// It was a project already.
    pub existed: bool,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct NewProject {
    pub path: String,
    pub name: String,
    /// Why the project has no first commit, when Git refused it.
    pub commit_error: Option<String>,
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    crate::shell::task::spawn_blocking(work).await.map_err(|error| format!("The Add project task stopped: {error}"))
}

/// The store's folder, `~/.agents/app`: where new projects go and where unfinished clones are written down.
fn store_root(app: &AppHandle) -> PathBuf {
    app.state::<Mutex<Store>>().lock().unwrap().root.clone()
}

fn projects_root(app: &AppHandle) -> PathBuf {
    store_root(app).join("projects")
}

/// Registers `path` as a project; whether it was one already.
fn register(app: &AppHandle, path: &str) -> Result<bool, String> {
    ade_core::projects::add(&mut app.state::<Mutex<Store>>().lock().unwrap(), path).map(|added| !added)
}

/// The active project's folder, which a relative path is under.
fn active_project(cwd: Option<&str>) -> Option<&Path> {
    cwd.map(str::trim).filter(|cwd| !cwd.is_empty()).map(Path::new)
}

#[tauri::command]
pub fn project_sources_info(store: State<Mutex<Store>>) -> SourcesInfo {
    let home = paths::home().map(|home| paths::display(&home)).unwrap_or_default();
    let store = store.lock().unwrap();
    let projects_root = paths::display(&store.root.join("projects"));
    let layers = store.layers("");
    let setting = |key: &str| layers.policy.get(key).unwrap_or(&layers.user[key]);
    let add_project_base_directory = setting("addProjectBaseDirectory").as_str().map(str::to_owned);
    let ghq_clone_layout = setting("ghqCloneLayout").as_bool().unwrap_or(false);
    SourcesInfo { home, projects_root, platform: std::env::consts::OS.to_string(), add_project_base_directory, ghq_clone_layout }
}

/// The subfolders of the folder `partial_path` names (`~/code/`), resolved like a typed project path.
#[tauri::command]
pub async fn project_browse(partial_path: String, cwd: Option<String>) -> Result<Listing, String> {
    let dir = paths::resolve(&partial_path, &paths::home()?, active_project(cwd.as_deref()))?;
    blocking(move || browse::list(&dir)).await?
}

/// Adds folder `path` as a project, making it first when `create` and it is missing.
#[tauri::command]
pub async fn project_add_folder(app: AppHandle, path: String, cwd: Option<String>, create: bool) -> Result<AddedFolder, String> {
    let folder = paths::resolve(&path, &paths::home()?, active_project(cwd.as_deref()))?;
    let shown = paths::display(&folder);
    let created = blocking(move || -> Result<bool, String> {
        crate::projects::check_parent(&folder)?;
        if folder.is_dir() {
            return Ok(false);
        }
        if folder.exists() {
            return Err(format!("Workspace root is not a directory: {}", paths::display(&folder)));
        }
        if !create {
            return Err(format!("Workspace root does not exist: {}", paths::display(&folder)));
        }
        std::fs::create_dir_all(&folder).map_err(|error| format!("Failed to create workspace root: {} ({error})", paths::display(&folder)))?;
        Ok(true)
    })
    .await??;
    let existed = register(&app, &shown)?;
    Ok(AddedFolder { path: shown, created, existed })
}

/// Creates project `name` in a new repository under the projects root; `folder` is the palette's slug of the name.
#[tauri::command]
pub async fn project_create_new(app: AppHandle, name: String, folder: String, exact_folder: Option<bool>) -> Result<NewProject, String> {
    let root = projects_root(&app);
    let shown_name = name.trim().to_string();
    let created = blocking(move || create::create(&run::Tool::system("git"), &root, &folder, &name, exact_folder.unwrap_or(false))).await??;
    let path = paths::display(&created.path);
    let registered = register(&app, &path).and_then(|_| ade_core::projects::save(&mut app.state::<Mutex<Store>>().lock().unwrap(), &path, None, &shown_name));
    if let Err(error) = registered {
        let _ = std::fs::remove_dir_all(&created.path);
        return Err(error);
    }
    Ok(NewProject { path, name: shown_name, commit_error: created.commit_error })
}

/// Registers the project at `destination` and starts cloning `remote_url` into it in the background.
#[tauri::command]
pub async fn project_clone_start(app: AppHandle, remote_url: String, destination: String, cwd: Option<String>, repository: Option<String>) -> Result<CloneSnapshot, String> {
    if destination.trim().is_empty() {
        return Err("Choose a destination path before cloning.".into());
    }
    let destination = paths::resolve(&destination, &paths::home()?, active_project(cwd.as_deref()))?;
    let request = clone::Request { remote_url, destination, repository };
    let root = store_root(&app);
    let snapshot = blocking(move || clone::claim(request, run::Tool::system("git"), &root)).await??;
    if let Err(error) = register(&app, &snapshot.path) {
        clone::forget(&snapshot.path);
        return Err(error);
    }
    clone::launch(&snapshot.path);
    Ok(snapshot)
}

/// Every clone running, failed or cancelled (a restart's interrupted ones among them), and those done in the last 30
/// seconds.
#[tauri::command]
pub async fn project_clones(app: AppHandle) -> Result<Vec<CloneSnapshot>, String> {
    let root = store_root(&app);
    blocking(move || clone::list(&root)).await
}

#[tauri::command]
pub async fn project_clone_cancel(app: AppHandle, path: String) -> Result<CloneSnapshot, String> {
    let root = store_root(&app);
    blocking(move || {
        clone::restore(&root);
        clone::cancel(&path)
    })
    .await?
}

#[tauri::command]
pub async fn project_clone_retry(app: AppHandle, path: String) -> Result<CloneSnapshot, String> {
    let root = store_root(&app);
    blocking(move || {
        clone::restore(&root);
        clone::retry(&path)
    })
    .await?
}

/// Stops tracking a clone; an unfinished checkout is emptied. The project stays. A folder that also holds files the
/// clone did not write keeps everything, and the clone stays, with the reason as the error.
#[tauri::command]
pub async fn project_clone_discard(app: AppHandle, path: String) -> Result<(), String> {
    let root = store_root(&app);
    blocking(move || {
        clone::restore(&root);
        clone::discard(&path)
    })
    .await?
}

/// Why a session in project `path` cannot start yet, for the composer: T3 Code's dispatch gate.
#[tauri::command]
pub async fn project_clone_block_reason(app: AppHandle, path: String) -> Result<Option<String>, String> {
    let root = store_root(&app);
    blocking(move || clone_block_reason(&root, &path).map(String::from)).await
}

#[tauri::command]
pub async fn project_github_status() -> Result<GithubStatus, String> {
    blocking(|| github::status(&github::gh())).await
}

#[tauri::command]
pub async fn project_github_lookup(repository: String) -> Result<GithubRepository, String> {
    blocking(move || github::lookup(&github::gh(), &repository)).await?
}
