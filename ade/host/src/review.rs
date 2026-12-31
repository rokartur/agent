//! The diff tab's command: a session's worktree changes against the commit it started from (#507),
//! plus extended `/changes` vs `/git` review commands in `review_commands.rs`.

#[path = "review_commands.rs"]
pub mod commands;

use std::path::PathBuf;
use std::sync::Mutex;

use crate::shell::State;
use ade_core::review;
use ade_core::store::Store;
use ade_core::workspace::{self, Worktree};
use serde::{Deserialize, Serialize};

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
    let cwd = PathBuf::from(store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?.cwd);
    crate::shell::task::spawn_blocking(move || {
        if !cwd.exists() || workspace::repo_of(&cwd).is_err() {
            return Ok(None);
        }
        let mut worktree = Worktree::of(&cwd)?;
        let refs = workspace::start_points(&worktree.repo).unwrap_or_default();
        if let Some(reference) = against {
            worktree.base = workspace::merge_base(&worktree.path, &reference)?;
        }
        // shortcut: the agent's lines (the attribution gutter) need the session's Wrote records; not read yet.
        let changes = review::changes(&worktree, &[])?;
        Ok(Some(Changes { patch: changes.patch, truncated: changes.truncated, omitted: changes.omitted as u32, branch: worktree.branch, start_from: worktree.start_from, refs }))
    })
    .await
    .map_err(|error| error.to_string())?
}
