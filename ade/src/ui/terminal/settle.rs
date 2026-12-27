//! Sessions that were settled: their project's settle scripts run once a folder, and the terminals that end with a
//! settle go (`project-settle.ts`).

use std::collections::{BTreeMap, HashSet};

use ade_core::layout::Tab;
use ade_core::workspace::job::SettleResult;
use ade_host::window::SessionInfo;
use ade_host::worktrees::{worktree_actions, worktree_settle};
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Global, Window};

use super::program;
use crate::host;
use crate::i18n::tr_with;
use crate::ui::nav::{Go, go};

/// The folders whose scripts run now.
#[derive(Default)]
struct Settling(HashSet<String>);

impl Global for Settling {}

/// These sessions were settled: their project's settle scripts run in a terminal of their own, once for a folder that
/// several of them share, and the terminals that end with a settle go.
pub fn settle(sessions: Vec<SessionInfo>, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    for (cwd, group) in folders(sessions) {
        if !cx.default_global::<Settling>().0.insert(cwd.clone()) {
            continue;
        }
        cx.spawn(async move |cx| {
            if let Err(error) = run(group, handle, cx).await {
                ask(handle, Go::Problem(error.into()), cx);
            }
            cx.update(|cx| cx.global_mut::<Settling>().0.remove(&cwd));
        })
        .detach();
    }
}

/// The sessions of this computer by their folder.
fn folders(sessions: Vec<SessionInfo>) -> BTreeMap<String, Vec<SessionInfo>> {
    let mut folders = BTreeMap::<String, Vec<SessionInfo>>::new();
    for session in sessions.into_iter().filter(|session| session.remote_host.is_none()) {
        folders.entry(session.cwd.clone()).or_default().push(session);
    }
    folders
}

fn ask(window: AnyWindowHandle, what: Go, cx: &mut AsyncApp) {
    let _ = window.update(cx, |_, window, cx| go(what, window, cx));
}

async fn run(group: Vec<SessionInfo>, window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<(), String> {
    let (project, cwd, first) = (group[0].project.clone(), group[0].cwd.clone(), group[0].id.clone());
    let of = project.clone();
    let actions = cx.update(|cx| host::call(move |app| worktree_actions(app, of), cx)).await?.actions;
    let owners: HashSet<String> = group.into_iter().map(|session| session.id).collect();
    let stops: HashSet<String> = actions.iter().filter(|action| action.stop_on_settle).map(|action| action.id.clone()).collect();
    let of = owners.clone();
    let mut ended = cx.update(|cx| program::settle_idle(of, cx)).await;
    ended.extend(cx.update(|cx| program::running_scripts(&owners, &stops, cx)));
    for terminal in ended {
        ask(window, Go::RemoveTab(Tab::Terminal { terminal }), cx);
    }
    if !actions.iter().any(|action| action.run_on_settle) {
        return Ok(());
    }
    let terminal = format!("{first}-settle{}", crate::ui::random_hex());
    cx.update(|cx| program::prepare_settle(&terminal, cwd.clone(), cx));
    ask(window, Go::AddTerminal(terminal.clone()), cx);
    let mut errors = Vec::new();
    match cx.update(|cx| host::call(move |app| worktree_settle(app, project, cwd), cx)).await {
        Ok(settled) => {
            for result in settled.results {
                match result {
                    SettleResult::Failed { name, failure } => {
                        errors.push(format!("{name}: {}", failure.message));
                        errors.extend(failure.tail);
                    }
                    SettleResult::NeedsApproval { name, .. } => {
                        let says = cx.update(|cx| tr_with("{name} needs approval in Project settings before it can run on settle.", &[("name", &name)], cx));
                        ask(window, Go::Problem(says), cx);
                    }
                    SettleResult::Ran { .. } | SettleResult::SkippedMainCheckout { .. } => {}
                }
            }
        }
        Err(error) => errors.push(error),
    }
    if errors.is_empty() {
        ask(window, Go::RemoveTab(Tab::Terminal { terminal }), cx);
    } else {
        cx.update(|cx| program::settle_failed(&terminal, errors, cx));
    }
    Ok(())
}
