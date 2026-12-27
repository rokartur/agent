//! Projects: adding one, its settings and scripts, its worktrees and the Projects page (`add-project*.tsx`,
//! `project-*.ts*`, `projects-page.tsx`, `worktrees*.ts*`, `workspace-picker.tsx`).

mod raw;
pub mod script_form;
pub mod sources;
pub mod worktrees;

use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Empty, Window};

use super::unbuilt::unbuilt;

unbuilt!(
    /// Page::Projects.
    ProjectsPage()
);

/// Adds a project.
pub fn add(_: &mut Window, _: &mut App) {}

pub fn settings(_project: String, _session: Option<String>, _: &mut Window, _: &mut App) {}

/// Adds a script to the project of a session (`ProjectScriptDialog`).
pub fn add_script(_session: String, _: &mut Window, _: &mut App) {}

/// Runs the script `action` of a session's project, after asking when it must; it says `Go::AddTerminal` with the
/// terminal it runs in (`ProjectActionDialog`).
pub fn run(_session: String, _action: String, _: &mut Window, _: &mut App) {}

/// What the picker of a worktree starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Choose,
    Cycle,
    Previous,
    Base,
}

/// Chooses the worktree or branch of a session.
pub fn pick_workspace(_session: String, _intent: Intent, _: &mut Window, _: &mut App) {}

/// The branch, the computer, the servers and the scripts of a session, under its composer; empty for one without a local
/// project (`workspaceControls` in workspace.tsx).
pub fn workspace_controls(_session: &SessionInfo, _: &mut Window, _: &mut App) -> AnyElement {
    Empty.into_any_element()
}

/// The scripts a project starts its sessions with: each asks before it runs, one after another.
pub fn run_defaults(_session: String, _actions: Vec<String>, _: &mut Window, _: &mut App) {}
