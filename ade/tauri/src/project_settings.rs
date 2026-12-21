//! Project settings: the actions of a project (`scripts` of `t3.json`, `commands` of `agent.json`) as a list the user
//! adds to, edits and deletes from, with every change shown first and written only after it is confirmed.
//!
//! The page names a session or a project, never a file: the folder comes from the store, and the files in it are read
//! without being trusted. A change is two calls. `project_settings_preview` writes nothing and returns what the file
//! would look like and what the change does; `project_settings_apply` writes exactly that text, once, if both files are
//! still as the review saw them. Saving does not run the script and does not approve it: the approval of a script that
//! runs by itself stays the user's, per exact text, in `worktrees.rs`.

mod diff;
mod edit;
mod json;
pub mod model;
mod service;
mod write;

#[cfg(test)]
mod tests;

use std::sync::Mutex;

use ade_core::store::Store;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use model::{Change, Preview, Snapshot, Target};

/// Heard by every window after a write: the files of `folder` changed, read them again.
pub const EVENT: &str = "project-settings-changed";

#[derive(Clone, Serialize)]
struct Changed {
    folder: String,
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| format!("The project settings task stopped: {error}. Nothing was changed."))
}

/// Resolves under the store's lock and releases it before any file or Git work.
fn resolve(app: &AppHandle, target: &Target) -> Result<service::Resolved, String> {
    let store = app.state::<Mutex<Store>>();
    let store = store.lock().unwrap();
    service::resolve(&store, target)
}

/// The actions, their sources, the worktree layout and what each approval says, for a session's project or a project.
#[tauri::command]
pub async fn project_settings_read(app: AppHandle, target: Target) -> Result<Snapshot, String> {
    let resolved = resolve(&app, &target)?;
    blocking(move || service::snapshot(&resolved)).await?
}

/// Shows what `change` would write, against the `revision` the page read. Writes nothing.
#[tauri::command]
pub async fn project_settings_preview(app: AppHandle, target: Target, revision: String, change: Change) -> Result<Preview, String> {
    let resolved = resolve(&app, &target)?;
    blocking(move || service::preview(&resolved, &revision, &change)).await?
}

/// Writes the text of the review `token` names. `acknowledged` is the user's yes to a change that removes something.
#[tauri::command]
pub async fn project_settings_apply(app: AppHandle, target: Target, token: String, acknowledged: bool) -> Result<Snapshot, String> {
    let resolved = resolve(&app, &target)?;
    let folder = resolved.folder.to_string_lossy().into_owned();
    let snapshot = blocking(move || service::apply(&resolved, &token, acknowledged)).await??;
    let _ = app.emit(EVENT, Changed { folder });
    Ok(snapshot)
}

/// Drops a review the user closed. Whether it was still there.
#[tauri::command]
pub fn project_settings_cancel(token: String) -> bool {
    service::cancel(&token)
}
