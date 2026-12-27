//! A project's scripts and the job that makes a worktree, over `web/look/pieces/projects.json`, which their twins on the
//! web read too.

use ade_core::workspace::job::{Event, ScriptStatus};
use ade_host::project_settings::model::{Approval, Fields, FolderKind, ScriptView, SetupView, Snapshot, Source, SourceState, WorktreeView};
use ade_host::worktrees::{EVENT, JobEvent};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::ui::projects::job::JobPanel;
use crate::ui::projects::settings::ProjectSettings;
use crate::{host, query};

const PROJECT: &str = "/work/site";

fn read<T: DeserializeOwned>(name: &str) -> T {
    let mut data: Value = serde_json::from_str(include_str!("../../../web/look/pieces/projects.json")).expect("the sample reads");
    serde_json::from_value(data[name].take()).expect("the sample reads")
}

fn script(value: &Value) -> ScriptView {
    let text = |key: &str| value[key].as_str().unwrap_or_default().to_string();
    let is = |key: &str| value[key] == true;
    ScriptView {
        id: text("id"),
        name: text("name"),
        command: text("command"),
        icon: text("icon"),
        run_on_worktree_create: is("run_on_worktree_create"),
        wait_for_setup: is("wait_for_setup"),
        run_on_settle: is("run_on_settle"),
        stop_on_settle: is("stop_on_settle"),
        preview_url: value["preview_url"].as_str().map(String::from),
        auto_open_preview: is("auto_open_preview"),
        source: text("source"),
        fields: Fields::Full,
        approval: value["approval"].as_object().map(|approval| Approval { approved: approval["approved"] == true, of: approval["of"].as_str().unwrap_or_default().into() }),
    }
}

fn snapshot() -> Snapshot {
    let source = |file: &str, state, detail: Option<&str>, scripts| Source { file: file.into(), path: format!("{PROJECT}/{file}"), state, detail: detail.map(String::from), scripts, reformats: false };
    let broken = "agent.json is not valid JSON. Agent left it unchanged; fix it by hand, then reload.";
    Snapshot {
        kind: FolderKind::Repository,
        folder: PROJECT.into(),
        project: PROJECT.into(),
        revision: "f:00".into(),
        sources: vec![source("t3.json", SourceState::Ok, None, 2), source("agent.json", SourceState::Broken, Some(broken), 1)],
        scripts: read::<Vec<Value>>("scripts").iter().map(script).collect(),
        warnings: vec!["The action \"x\" has no command and is left out.".into()],
        max_scripts: 50,
        write_blocked: None,
        setup: Some(SetupView { script: "bun install --frozen-lockfile\nbun run build".into(), file: "t3.json".into(), approved: true }),
        cleanup: None,
        worktree: Some(WorktreeView { shared: vec!["node_modules".into()], branch_prefix: "agent/".into(), start_from: None, sparse: vec![], submodules: "none".into() }),
        layout_error: None,
    }
}

pub fn scripts(window: &mut Window, cx: &mut App) -> AnyElement {
    let page = window.use_keyed_state("scripts", cx, |window, cx| {
        let answers = (
            query::query(format!("project-settings/project:{PROJECT}"), |_| async { Ok(snapshot()) }, cx),
            query::query(format!("worktree-approvals/{PROJECT}"), |_| async { Ok(read::<Vec<ScriptStatus>>("approvals")) }, cx),
        );
        (cx.new(|cx| ProjectSettings::new(PROJECT.into(), None, window, cx)), answers)
    });
    let page = page.read(cx).0.clone();
    div().p(px(24.)).child(page).into_any_element()
}

pub fn jobs(window: &mut Window, cx: &mut App) -> AnyElement {
    let panels = window.use_keyed_state("jobs", cx, |_, cx| {
        let jobs = read::<Vec<Vec<Event>>>("jobs").into_iter().enumerate().map(|(at, events)| {
            let job = format!("job-{at}");
            let panel = cx.new(|cx| JobPanel::new(job.clone(), true, Some(std::rc::Rc::new(|_, _| {})), cx));
            for (seq, event) in events.into_iter().enumerate() {
                let _ = host::app(cx).emit(EVENT, JobEvent { job: job.clone(), seq: seq as u64, event });
            }
            panel
        });
        jobs.collect::<Vec<_>>()
    });
    let panels = panels.read(cx).clone();
    div().p(px(24.)).flex().flex_col().gap(px(24.)).children(panels).into_any_element()
}
