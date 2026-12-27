//! Projects: adding one, its settings and scripts, its worktrees and the Projects page (`add-project*.tsx`,
//! `project-*.ts*`, `projects-page.tsx`, `worktrees*.ts*`, `workspace-picker.tsx`).

pub mod actions;
mod add;
mod cleanup;
pub mod icon;
pub mod inventory;
pub mod job;
mod page;
mod picker;
pub mod raw;
pub mod script_form;
pub mod settings;
pub mod sources;
#[cfg(test)]
mod tests;
pub mod toasts;
pub mod worktrees;

use std::collections::VecDeque;

use ade_core::workspace::plan::Action;
use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::data;
pub use page::ProjectsPage;

/// Adds a project.
pub fn add(window: &mut Window, cx: &mut App) {
    add::open(window, cx);
}

/// The settings of a project; those of the folder of `session` when that is not a project yet.
pub fn settings(project: String, session: Option<String>, window: &mut Window, cx: &mut App) {
    settings::open(project, session, window, cx);
}

/// Settings → Projects → Project scripts.
pub fn settings_page(project: String, window: &mut Window, cx: &mut App) -> AnyElement {
    let page = window.use_keyed_state(gpui_kit::SharedString::from(format!("project scripts {project}")), cx, |window, cx| cx.new(|cx| settings::ProjectSettings::new(project, None, window, cx)));
    page.read(cx).clone().into_any_element()
}

/// Adds a script to the project of a session (`ProjectScriptDialog`).
pub fn add_script(session: String, window: &mut Window, cx: &mut App) {
    settings::add_script(session, window, cx);
}

/// Asks before the scripts `ids` of the session's project run, one after another.
fn ask(session: &str, ids: &[String], window: &mut Window, cx: &mut App) {
    let Some(session) = data::session(session, cx) else { return };
    let known: Vec<Action> = data::actions(&session.project, cx).data(cx).map(|view| view.actions.clone()).unwrap_or_default();
    let actions: VecDeque<Action> = ids.iter().filter_map(|id| known.iter().find(|action| action.id == *id)).cloned().collect();
    actions::ask(session, actions, window, cx);
}

/// Runs the script `action` of a session's project, after asking when it must; it says `Go::AddTerminal` with the
/// terminal it runs in (`ProjectActionDialog`).
pub fn run(session: String, action: String, window: &mut Window, cx: &mut App) {
    ask(&session, &[action], window, cx);
}

/// What the picker of a worktree starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Choose,
    Cycle,
    Previous,
    Base,
}

/// Chooses the worktree or branch of a session.
pub fn pick_workspace(session: String, intent: Intent, window: &mut Window, cx: &mut App) {
    picker::open(session, intent, window, cx);
}

/// The branch, the computer, the servers and the scripts of a session, under its composer; empty for one without a local
/// project (`workspaceControls` in workspace.tsx).
pub fn workspace_controls(session: &SessionInfo, window: &mut Window, cx: &mut App) -> AnyElement {
    actions::controls(session, window, cx)
}

/// The scripts a project starts its sessions with: each asks before it runs, one after another.
pub fn run_defaults(session: String, actions: Vec<String>, window: &mut Window, cx: &mut App) {
    ask(&session, &actions, window, cx);
}

/// "Managed by <organization>." where the managed policy locks a setting.
// shortcut: without its link to the support page; `settings::policy::managed_by` takes its place once that area is in.
fn managed_by(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let policy = window.use_keyed_state("managed", cx, |_, cx| {
        let held = crate::query::blocking("managed-policy", |app| Ok(ade_host::settings::managed_policy(app.state())), cx);
        let watching = crate::query::watch(&held, cx);
        (held, watching)
    });
    let owner = policy.read(cx).0.data(cx)?.as_ref().as_ref()?.owner.clone();
    let words = crate::i18n::tr_with("Managed by {organization}.", &[("organization", &owner)], cx);
    Some(gpui_kit::div().text_color(crate::look::look(cx).text_secondary).child(words).into_any_element())
}
