//! The pages of scheduled tasks and workflows over `web/look/pieces/automations.json`, which their twins on the web read
//! too: whoever asks for an answer first says where it comes from, so the pages find these and never ask the host.

use ade_host::automations::model::{Definition, ListenerView, Run, Settings, Task, TaskView, Upcoming, View};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Window, div, px};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::query;
use crate::ui::automations::WorkflowsPage;
use crate::ui::automations::parts::{Fails, KEY, now};
use crate::ui::automations::tasks::ScheduledTasks;

fn data(name: &str) -> Value {
    serde_json::from_str::<Value>(include_str!("../../../web/look/pieces/automations.json")).expect("the sample reads")[name].take()
}

fn read<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("the sample reads")
}

fn view() -> View {
    let mut data = data("view");
    let tasks: Vec<Value> = read(data["tasks"].take());
    let of = |value: Value| TaskView {
        next_run_at: value["next_run_at"].as_u64(),
        blocked: value["blocked"].as_str().map(String::from),
        has_secret: false,
        active_runs: read(value["active_runs"].clone()),
        task: read::<Task>(value),
    };
    View {
        tasks: tasks.into_iter().map(of).collect(),
        settings: read::<Settings>(data["settings"].take()),
        listener: ListenerView { running: false, origin: None, error: None },
        webhook_denial: None,
        utc_offset_minutes: 60,
        revision: 1,
    }
}

fn definitions() -> Vec<Definition> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let of = |value: Value| Definition {
        file: text(&value["file"]),
        name: text(&value["name"]),
        description: text(&value["description"]),
        phases: read(value["phases"].clone()),
        problem: read(value["problem"].clone()),
        hash: text(&value["hash"]),
        modified: 0,
    };
    read::<Vec<Value>>(data("definitions")).into_iter().map(of).collect()
}

/// Answers for the pages, held for as long as the piece shows.
fn answers(window: &mut Window, cx: &mut App) {
    window.use_keyed_state("answers", cx, |_, cx| {
        let hour = 3_600_000;
        let until = now().div_ceil(hour) * hour + 7 * 24 * hour;
        let upcoming = || read::<Vec<Value>>(data("upcoming")).into_iter().map(|run| Upcoming { task: "task-1".into(), at: read(run["at"].clone()) }).collect::<Vec<_>>();
        (
            query::query(format!("{KEY}/view"), |_| async { Ok(view()) }, cx),
            query::query(format!("{KEY}/definitions"), |_| async { Ok(definitions()) }, cx),
            query::query(format!("{KEY}/runs/workflows"), |_| async { Ok(read::<Vec<Run>>(data("runs"))) }, cx),
            query::query(format!("{KEY}/upcoming/{until}/1"), move |_| async move { Ok(upcoming()) }, cx),
        )
    });
}

pub fn scheduled_tasks(window: &mut Window, cx: &mut App) -> AnyElement {
    answers(window, cx);
    let page = tasks(window, cx);
    div().p(px(24.)).child(page).into_any_element()
}

fn tasks(window: &mut Window, cx: &mut App) -> Entity<ScheduledTasks> {
    window
        .use_keyed_state("tasks", cx, |_, cx| {
            cx.new(|cx| {
                let mut page = ScheduledTasks::new(Some("/work/site".into()), Vec::new(), None, cx);
                page.set_failure(Some("Saving the task failed. Give the task a name.".into()));
                page
            })
        })
        .read(cx)
        .clone()
}

/// The dialog of a new task, which opens once the page knows whether there are workflows to run.
pub fn task_form(window: &mut Window, cx: &mut App) -> AnyElement {
    answers(window, cx);
    let page = tasks(window, cx);
    let opened = window.use_keyed_state("opened", cx, |_, _| false);
    if !*opened.read(cx) {
        opened.update(cx, |opened, _| *opened = true);
        window.defer(cx, move |window, cx| {
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
                    let _ = cx.update(|window, cx| page.update(cx, |page, cx| page.new_task(window, cx)));
                })
                .detach();
        });
    }
    div().into_any_element()
}

pub fn workflows(window: &mut Window, cx: &mut App) -> AnyElement {
    answers(window, cx);
    let page = window.use_keyed_state("workflows", cx, |window, cx| cx.new(|cx| WorkflowsPage::new(Some("/work/site".into()), window, cx)));
    div().size_full().child(page.read(cx).clone()).into_any_element()
}
