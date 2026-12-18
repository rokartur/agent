//! The diff tab's command: a session's worktree changes against the commit it started from (#507).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use ade_core::event::{self, Event};
use ade_core::review;
use ade_core::store::{self, Store};
use ade_core::workspace::{self, Worktree};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Serialize, specta::Type)]
pub struct Changes {
    /// Unified diff of every changed and untracked file; `truncated` when its last hunk was cut at 3 MiB.
    pub patch: String,
    pub truncated: bool,
    /// Untracked files left out of `patch`.
    pub omitted: u32,
    /// Empty on a detached HEAD.
    pub branch: String,
    /// The ref the branch started from, empty when ADE did not make the branch.
    pub start_from: String,
    pub refs: Vec<String>,
    /// Modified-side line numbers keyed by repository-relative Git paths.
    pub agent_lines: HashMap<String, Vec<usize>>,
}

/// A diff comment on lines `start..=end` of `path`: of the current file, or of the base when `removed`.
#[derive(Debug, Deserialize, specta::Type)]
pub struct ReviewComment {
    pub path: String,
    pub start: u32,
    pub end: u32,
    pub removed: bool,
    pub text: String,
}

/// The comments as one prompt for the agent, anchored by path and line.
#[tauri::command]
pub fn review_prompt(comments: Vec<ReviewComment>) -> String {
    let comments: Vec<review::Comment> =
        comments.into_iter().map(|comment| review::Comment { path: comment.path, start: comment.start as usize, end: comment.end as usize, removed: comment.removed, text: comment.text }).collect();
    review::comments_prompt(&comments)
}

/// Session `id`'s changes, or none when its folder is gone or not in a git repository.
#[tauri::command]
pub async fn session_changes(store: State<'_, Mutex<Store>>, id: String, against: Option<String>) -> Result<Option<Changes>, String> {
    let (cwd, log) = {
        let store = store.lock().unwrap();
        let cwd = store.session(&id).ok_or_else(|| format!("no session {id}"))?.cwd;
        (PathBuf::from(cwd), store.session_log(&id))
    };
    tauri::async_runtime::spawn_blocking(move || {
        if !cwd.exists() || workspace::repo_of(&cwd).is_err() {
            return Ok(None);
        }
        let worktree = review_worktree(&cwd, against.as_deref())?;
        let refs = workspace::start_points(&worktree.repo).unwrap_or_default();
        let mut writes = store::read_records(&log);
        writes.retain(|record| matches!(record.event, Event::Wrote { .. } | Event::Rewind { .. }));
        let changes = review::changes(&worktree, &event::retire(writes))?;
        let agent_lines = changes.agent_lines.into_iter().map(|(path, lines)| (path.replace(std::path::MAIN_SEPARATOR, "/"), lines)).collect();
        Ok(Some(Changes { patch: changes.patch, truncated: changes.truncated, omitted: changes.omitted as u32, branch: worktree.branch, start_from: worktree.start_from, refs, agent_lines }))
    })
    .await
    .map_err(|error| error.to_string())?
}

fn review_worktree(cwd: &std::path::Path, against: Option<&str>) -> Result<Worktree, String> {
    let mut worktree = Worktree::of(cwd)?;
    if let Some(reference) = against {
        worktree.base = workspace::merge_base(&worktree.path, reference)?;
    }
    Ok(worktree)
}

#[tauri::command]
pub async fn review_images(store: State<'_, Mutex<Store>>, id: String, against: Option<String>, path: String, old_path: Option<String>) -> Result<(Option<String>, Option<String>), String> {
    let cwd = store.lock().unwrap().session(&id).ok_or("Unknown session")?.cwd;
    tauri::async_runtime::spawn_blocking(move || {
        let before_path = old_path.as_deref().unwrap_or(&path);
        for name in [before_path, &path] {
            if name.is_empty() || !std::path::Path::new(name).components().all(|c| matches!(c, std::path::Component::Normal(_))) {
                return Err("Invalid image path".into());
            }
        }
        let worktree = review_worktree(std::path::Path::new(&cwd), against.as_deref())?;
        let data_url = |name, read: fn(&Worktree, &str) -> Option<Vec<u8>>| {
            let mime = ade_core::prompt::image_mime(name)?;
            Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(read(&worktree, name)?)))
        };
        Ok((data_url(before_path, review::base_image), data_url(&path, review::working_image)))
    })
    .await
    .map_err(|error| error.to_string())?
}
