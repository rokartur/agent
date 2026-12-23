//! Extended Git & Review Tauri commands: `/changes` vs `/git` snapshots, multi-repo/worktree discovery,
//! file and hunk staging/unstaging/discarding, and safe commit confirmation with structured error recovery.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ade_core::review::git::{self, CheckoutInfo, CommitError, CommitOutcome, CommitRequest, DiffScope, LineCounts, ReviewSnapshot};
use ade_core::review::hunks::{self, HunkAction};
use ade_core::store::Store;
use ade_core::workspace;
use serde::Serialize;
use tauri::State;

/// Result of `review_commit`: either the created commit or a structured, recoverable error.
#[derive(Debug, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ReviewCommitResponse {
    Committed(CommitOutcome),
    Error(CommitError),
}

/// Resolves the target checkout directory for a session, restricting any explicit `checkout` to the session's
/// discovered repositories and worktrees so the webview cannot run git in arbitrary directories.
pub(crate) fn resolve_allowed_checkout(session_cwd: &Path, checkout: Option<&str>) -> Result<PathBuf, String> {
    let Some(requested) = checkout.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(session_cwd.to_path_buf());
    };
    let requested_canon = ade_core::workspace::canonicalize(requested).map_err(|error| format!("Cannot resolve checkout '{requested}': {error}"))?;
    let session_canon = ade_core::workspace::canonicalize(session_cwd).ok();
    if session_canon.as_deref() == Some(requested_canon.as_path()) {
        return Ok(requested_canon);
    }
    let discovered = git::discover_checkouts(session_cwd);
    if discovered.iter().any(|item| Path::new(&item.path) == requested_canon) {
        return Ok(requested_canon);
    }
    Err(format!("Checkout '{requested}' is outside this session's workspace repositories."))
}

fn ensure_idle_for_mutation(store: &Store, id: &str, target: &Path, session_cwd: &Path) -> Result<(), String> {
    if !store.running().contains(id) {
        return Ok(());
    }
    let same = match (ade_core::workspace::canonicalize(target), ade_core::workspace::canonicalize(session_cwd)) {
        (Ok(a), Ok(b)) => a == b,
        _ => target == session_cwd,
    };
    if same {
        return Err("Wait for the agent's turn to finish before modifying Git state in this checkout.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn review_image(store: State<'_, Mutex<Store>>, id: String, scope: DiffScope, checkout: Option<String>, path: String, old_path: Option<String>) -> Result<serde_json::Value, String> {
    use base64::Engine as _;
    let meta = store.lock().unwrap().session(&id).ok_or("The session is closed.")?;
    if ade_core::agents::attach::host(&meta.command).is_some() {
        return Err("Image comparison requires a local checkout.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_allowed_checkout(Path::new(&meta.cwd), checkout.as_deref())?;
        let before_path = old_path.as_deref().unwrap_or(&path);
        let mime = |path| ade_core::prompt::image_mime(path).ok_or("Unsupported image format.");
        let (before, after) = (mime(before_path)?, mime(&path)?);
        let sides = git::review_image(&dir, &scope, &path, before_path)?;
        let data = |mime: &str, bytes: Vec<u8>| format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes));
        Ok(serde_json::json!({"before":sides.before.map(|bytes| data(before, bytes)),"after":sides.after.map(|bytes| data(after, bytes))}))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Reads a full `/changes` or `/git` review snapshot for session `id`.
#[tauri::command]
pub async fn review_snapshot(
    store: State<'_, Mutex<Store>>,
    sessions: State<'_, crate::ipc::Sessions>,
    id: String,
    scope: DiffScope,
    checkout: Option<String>,
    ignore_whitespace: Option<bool>,
) -> Result<Option<ReviewSnapshot>, String> {
    let (session_cwd, records) = {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        (PathBuf::from(&meta.cwd), sessions.records(&store, &meta)?)
    };
    let ignore_ws = ignore_whitespace.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_allowed_checkout(&session_cwd, checkout.as_deref())?;
        if !dir.exists() || workspace::repo_of(&dir).is_err() {
            return Ok(None);
        }
        git::snapshot(&dir, &scope, &records, ignore_ws).map(Some)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The changed lines of session `id`'s checkout; none when its folder is gone or not in a git repository.
#[tauri::command]
pub async fn review_line_counts(store: State<'_, Mutex<Store>>, id: String) -> Result<Option<LineCounts>, String> {
    let cwd = PathBuf::from(store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?.cwd);
    tauri::async_runtime::spawn_blocking(move || {
        if !cwd.exists() || workspace::repo_of(&cwd).is_err() {
            return Ok(None);
        }
        git::line_counts(&cwd).map(Some)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Lists every repository checkout and linked worktree visible from session `id`'s folder (`/git`).
#[tauri::command]
pub async fn review_checkouts(store: State<'_, Mutex<Store>>, id: String) -> Result<Vec<CheckoutInfo>, String> {
    let cwd = PathBuf::from(store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?.cwd);
    tauri::async_runtime::spawn_blocking(move || {
        if !cwd.exists() {
            return Ok(Vec::new());
        }
        Ok(git::discover_checkouts(&cwd))
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Stages or unstages all changes of a single file.
#[tauri::command]
pub async fn review_stage_file(store: State<'_, Mutex<Store>>, id: String, checkout: Option<String>, path: String, staged: bool) -> Result<(), String> {
    let (session_cwd, running) = {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        (PathBuf::from(meta.cwd), store.running().contains(&id))
    };
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_allowed_checkout(&session_cwd, checkout.as_deref())?;
        if running && ade_core::workspace::canonicalize(&dir).ok() == ade_core::workspace::canonicalize(session_cwd).ok() {
            return Err("Wait for the agent's turn to finish before staging or unstaging files.".into());
        }
        git::stage_file(&dir, &path, staged)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Stages or unstages every changed file in the checkout.
#[tauri::command]
pub async fn review_stage_all(store: State<'_, Mutex<Store>>, id: String, checkout: Option<String>, staged: bool) -> Result<(), String> {
    let (session_cwd, running) = {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        (PathBuf::from(meta.cwd), store.running().contains(&id))
    };
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_allowed_checkout(&session_cwd, checkout.as_deref())?;
        if running && ade_core::workspace::canonicalize(&dir).ok() == ade_core::workspace::canonicalize(session_cwd).ok() {
            return Err("Wait for the agent's turn to finish before staging or unstaging files.".into());
        }
        git::stage_all(&dir, staged)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Discards working-tree changes for a single file (or deletes an untracked file).
#[tauri::command]
pub async fn review_discard_file(store: State<'_, Mutex<Store>>, id: String, checkout: Option<String>, path: String, untracked: bool) -> Result<(), String> {
    let (session_cwd, running) = {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        (PathBuf::from(meta.cwd), store.running().contains(&id))
    };
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_allowed_checkout(&session_cwd, checkout.as_deref())?;
        if running && ade_core::workspace::canonicalize(&dir).ok() == ade_core::workspace::canonicalize(session_cwd).ok() {
            return Err("Wait for the agent's turn to finish before discarding file changes.".into());
        }
        git::discard_file(&dir, &path, untracked)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Stages, unstages, or discards a single unified hunk patch.
#[tauri::command]
pub async fn review_apply_hunk(store: State<'_, Mutex<Store>>, id: String, checkout: Option<String>, patch: String, action: HunkAction) -> Result<(), String> {
    let (session_cwd, running) = {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        (PathBuf::from(meta.cwd), store.running().contains(&id))
    };
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_allowed_checkout(&session_cwd, checkout.as_deref())?;
        if running && ade_core::workspace::canonicalize(&dir).ok() == ade_core::workspace::canonicalize(session_cwd).ok() {
            return Err("Wait for the agent's turn to finish before modifying hunks.".into());
        }
        hunks::apply_hunk(&dir, &patch, action)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Commits staged, all, or selected paths with branch/conflict/confirmation guards and structured error recovery.
#[tauri::command]
pub async fn review_commit(store: State<'_, Mutex<Store>>, id: String, checkout: Option<String>, request: CommitRequest) -> Result<ReviewCommitResponse, String> {
    let session_cwd = {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        let cwd = PathBuf::from(meta.cwd);
        let target = checkout.as_deref().map(PathBuf::from).unwrap_or_else(|| cwd.clone());
        ensure_idle_for_mutation(&store, &id, &target, &cwd)?;
        cwd
    };
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_allowed_checkout(&session_cwd, checkout.as_deref())?;
        match git::commit_changes(&dir, &request) {
            Ok(outcome) => Ok(ReviewCommitResponse::Committed(outcome)),
            Err(error) => Ok(ReviewCommitResponse::Error(*error)),
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::review::git::{CommitMode, ReviewMode};
    use ade_core::review::hunks::FilePatch;

    #[test]
    fn resolve_allowed_checkout_blocks_arbitrary_directories() {
        let root = std::env::temp_dir().join(format!("ade-tauri-review-sec-{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("ade-tauri-review-outside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let err = resolve_allowed_checkout(&root, Some(&outside.to_string_lossy())).unwrap_err();
        assert!(err.contains("outside this session's workspace repositories"), "{err}");
        assert_eq!(resolve_allowed_checkout(&root, Some(&root.to_string_lossy())).unwrap(), ade_core::workspace::canonicalize(&root).unwrap());

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn new_review_types_export_cleanly_through_specta() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<ReviewMode>()
                .register::<DiffScope>()
                .register::<ReviewSnapshot>()
                .register::<CheckoutInfo>()
                .register::<HunkAction>()
                .register::<FilePatch>()
                .register::<CommitMode>()
                .register::<CommitRequest>()
                .register::<ReviewCommitResponse>(),
        );
        let ts = specta_typescript::Typescript::default().export(&types, specta_serde::PhasesFormat).unwrap();
        assert!(ts.contains("export type ReviewSnapshot"));
        assert!(ts.contains("export type ReviewCommitResponse"));
        assert!(ts.contains("export type DiffScope"));
        assert!(ts.contains("export type CheckoutInfo"));
        assert!(ts.contains("export type HunkAction"));
    }
}
