//! The arrow down in an empty field shows what a served session runs in the background, one button for each kind of task
//! and each workflow (`composer-background.tsx`).

use std::collections::BTreeSet;
use std::rc::Rc;

use ade_host::ipc::{SessionAction, SessionReply, SessionTask, session_action};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, EventEmitter, FocusHandle, Keystroke, Role, SharedString, Subscription, Task, Window, div, px};

use super::slots::Panel;
use crate::host;
use crate::i18n::tr;
use crate::ui::keys;
use crate::ui::kit::button::{Button, Size, Variant};

const GROUPS: [(&str, &str); 4] = [("shell", "Shells"), ("agent", "Agents"), ("session", "Sessions"), ("job", "Scheduled")];

#[derive(Clone)]
pub struct Row {
    pub label: SharedString,
    pub panel: Panel,
    /// The command that stops it.
    stop: Option<String>,
}

/// The tasks that can still be stopped or run on their own, but not the agents a workflow already shows.
fn live(task: &SessionTask, commands: &BTreeSet<&str>, agents: &BTreeSet<&str>) -> bool {
    matches!(task.kind.as_str(), "session" | "job") || (commands.contains(&*format!("/tasks stop {} {}", task.kind, task.id)) && !(task.kind == "agent" && agents.contains(&*task.id)))
}

fn rows_of(session: &str, mut tasks: SessionReply, flows: Option<SessionReply>, words: impl Fn(&str) -> SharedString) -> Vec<Row> {
    let runs = flows.as_ref().and_then(|flows| flows.workflows.as_deref()).unwrap_or_default();
    let agents: BTreeSet<&str> = runs.iter().flat_map(|run| &run.phases).flat_map(|phase| &phase.steps).filter_map(|step| step.agent.as_deref()).collect();
    let mut entries = tasks.tasks.take().unwrap_or_default();
    let counts = {
        let commands: BTreeSet<&str> = tasks.choices.iter().map(|choice| &*choice.command).collect();
        // Sorted once, as in the CLI, so that the selection cannot move while it is steered.
        entries.sort_by_key(|task| !live(task, &commands, &agents));
        GROUPS.map(|(scope, _)| entries.iter().filter(|task| task.kind == scope && live(task, &commands, &agents)).count())
    };
    tasks.tasks = Some(entries);
    let tasks = Rc::new(tasks);
    let panel = |command: &str, reply: &Rc<SessionReply>| Panel { session: session.into(), command: command.into(), reply: reply.clone(), copied: false, scope: None, first: None };
    let mut rows: Vec<Row> = GROUPS
        .iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|((scope, label), count)| Row { label: format!("{} · {count}", words(label)).into(), panel: Panel { scope: Some(scope), ..panel("/tasks", &tasks) }, stop: None })
        .collect();
    if let Some(flows) = flows.map(Rc::new) {
        for run in flows.workflows.iter().flatten() {
            let works = run.phases.iter().flat_map(|phase| &phase.steps).any(|step| step.agent.is_some() && step.status == "running");
            if !matches!(run.status.as_str(), "running" | "paused") && !works {
                continue;
            }
            let stop = format!("/workflows stop {}", run.id);
            rows.push(Row {
                label: format!("{} · {}", run.name, run.summary).into(),
                panel: Panel { first: Some(run.id.clone()), ..panel("/workflows", &flows) },
                stop: flows.choices.iter().any(|choice| choice.command == stop).then_some(stop),
            });
        }
    }
    rows
}

/// What runs behind session `id`. A host older than workflows still says its tasks.
pub fn read(id: &str, cx: &App) -> Task<Result<Vec<Row>, String>> {
    let ask = |text: &'static str| {
        let id = id.to_string();
        host::call(move |app| session_action(app, id, SessionAction::Command, text.into()), cx)
    };
    let (tasks, flows, id) = (ask("/tasks"), ask("/workflows"), id.to_string());
    cx.spawn(async move |cx| {
        let tasks = tasks.await?;
        let flows = flows.await.ok();
        Ok(cx.update(|cx| rows_of(&id, tasks, flows, |label| tr(label, cx))))
    })
}

pub enum BackgroundEvent {
    /// The field has the keyboard again when `restore`.
    Closed { restore: bool },
    Open(Panel),
    Stop(String),
}

pub struct Background {
    rows: Vec<Row>,
    focus: Vec<FocusHandle>,
    _keys: Subscription,
}

impl EventEmitter<BackgroundEvent> for Background {}

impl Background {
    pub fn new(rows: Vec<Row>, window: &mut Window, cx: &mut Context<Background>) -> Background {
        let focus: Vec<FocusHandle> = rows.iter().map(|_| cx.focus_handle()).collect();
        if let Some(first) = focus.first() {
            first.focus(window, cx);
        }
        let this = cx.weak_entity();
        let pressed = cx.intercept_keystrokes(move |event, window, cx| {
            if !keys::taken(cx) && this.update(cx, |this, cx| this.key(&event.keystroke, window, cx)).unwrap_or(false) {
                keys::take(cx);
            }
        });
        Background { rows, focus, _keys: pressed }
    }

    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(at) = self.focus.iter().position(|focus| focus.is_focused(window)) else { return false };
        if stroke.modifiers.modified() {
            return false;
        }
        let repeats = keys::held(cx);
        let to = match stroke.key.as_str() {
            "escape" => None,
            "up" if at == 0 => None,
            "left" | "up" => Some(at.wrapping_sub(1)),
            "right" | "down" => Some(at + 1),
            "x" => {
                if let Some(stop) = self.rows[at].stop.clone().filter(|_| !repeats) {
                    cx.emit(BackgroundEvent::Stop(stop));
                }
                return true;
            }
            // The Enter that opened the row's panel is still held.
            "enter" => return repeats,
            _ => return false,
        };
        let Some(to) = to else {
            cx.emit(BackgroundEvent::Closed { restore: true });
            return true;
        };
        // Sideways only among the kinds of tasks, which stand in one row.
        let sideways = matches!(stroke.key.as_str(), "left" | "right");
        let grouped = |at: usize| self.rows.get(at).is_some_and(|row| row.panel.scope.is_some());
        if let Some(focus) = self.focus.get(to).filter(|_| !sideways || (grouped(at) && grouped(to))) {
            focus.focus(window, cx);
        }
        true
    }

    fn row(&self, at: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let panel = row.panel.clone();
        Button::new(("background", at))
            .size_of(Size::Sm)
            .variant(Variant::Secondary)
            .track_focus(&self.focus[at])
            .label(row.label.clone())
            .min_w_0()
            .max_w_full()
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(BackgroundEvent::Open(panel.clone()))))
            .into_any_element()
    }
}

impl Render for Background {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The keyboard went elsewhere: the row is for a glance.
        if window.is_window_active() && !self.focus.iter().any(|focus| focus.is_focused(window)) && window.focused(cx).is_some() {
            cx.defer_in(window, |this, window, cx| {
                if !this.focus.iter().any(|focus| focus.is_focused(window)) {
                    cx.emit(BackgroundEvent::Closed { restore: false });
                }
            });
        }
        let rows: Vec<_> = self.rows.iter().enumerate().map(|(at, row)| self.row(at, row, cx)).collect();
        div().id("background").role(Role::Group).aria_label(tr("Background work", cx)).flex().flex_wrap().flex_none().gap(px(4.)).max_h(px(128.)).overflow_y_scroll().py(px(4.)).children(rows)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn reply(value: Value) -> SessionReply {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_row_for_each_kind_of_task_and_each_workflow_that_runs() {
        let tasks = reply(json!({
            "text": "",
            "choices": [{ "label": "Stop", "command": "/tasks stop shell 1" }, { "label": "Stop", "command": "/tasks stop agent a" }],
            "tasks": [
                { "kind": "shell", "id": "0", "summary": "done" },
                { "kind": "shell", "id": "1", "summary": "sleep" },
                { "kind": "agent", "id": "a", "summary": "in the workflow" },
                { "kind": "job", "id": "j", "summary": "nightly" },
            ],
        }));
        let run = |id: &str, status: &str| json!({ "id": id, "name": "Review", "summary": "1/2", "status": status, "description": "", "logs": [], "resumeFromRunId": null, "phases": [{ "title": "", "summary": "", "steps": [{ "label": "", "summary": "", "status": "done", "agent": "a" }] }] });
        let flows = reply(json!({ "text": "", "choices": [{ "label": "Stop", "command": "/workflows stop w" }], "workflows": [run("w", "running"), run("old", "done")] }));
        let rows = rows_of("s", tasks, Some(flows), |label| label.to_string().into());
        assert_eq!(rows.iter().map(|row| row.label.as_ref()).collect::<Vec<_>>(), ["Shells · 1", "Scheduled · 1", "Review · 1/2"]);
        assert_eq!(rows[2].stop.as_deref(), Some("/workflows stop w"));
        // What can be stopped comes first in the panel.
        assert_eq!(rows[0].panel.reply.tasks.as_ref().unwrap()[0].id, "1");
    }
}
