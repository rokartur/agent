//! The background work of a session over the message field, opened with the arrow down in an empty one: its shells,
//! agents, sessions and scheduled tasks by kind, and each workflow that runs (`composer-background.tsx`).

use std::collections::BTreeSet;
use std::rc::Rc;

use ade_host::ipc::{SessionAction, SessionChoice, SessionReply, SessionTask, SessionWorkflow, session_action};
use ade_host::shell::AppHandle;
use gpui_kit::prelude::*;
use gpui_kit::{Context, EventEmitter, FocusHandle, KeyDownEvent, Role, SharedString, Window, div, px};

use crate::ui::kit::button::{Button, Size, Variant};

const GROUPS: [(&str, &str); 4] = [("shell", "Shells"), ("agent", "Agents"), ("session", "Sessions"), ("job", "Scheduled")];

/// What a row opens: the panel of `command` over an answer already here, with `scope` the kind of task it shows.
#[derive(Clone)]
pub struct Target {
    pub command: &'static str,
    pub scope: Option<&'static str>,
    pub choices: Rc<Vec<SessionChoice>>,
    /// The tasks, those that run first. The order holds while the panel is open, so its selection does not move.
    pub tasks: Rc<Vec<SessionTask>>,
    /// The workflows, the one of the row first.
    pub workflows: Rc<Vec<Rc<SessionWorkflow>>>,
}

#[derive(Clone)]
pub struct Row {
    pub label: SharedString,
    pub target: Target,
    /// The command that stops the workflow.
    pub stop: Option<String>,
}

/// Asks the session for its work.
pub async fn rows(app: AppHandle, session: String) -> Result<Vec<Row>, String> {
    let tasks = session_action(app.clone(), session.clone(), SessionAction::Command, "/tasks".into()).await?;
    // A host from before workflows still has its ordinary tasks.
    let flows = session_action(app, session, SessionAction::Command, "/workflows".into()).await.ok();
    Ok(rows_of(tasks, flows))
}

fn rows_of(reply: SessionReply, flows: Option<SessionReply>) -> Vec<Row> {
    let (runs, flow_choices) = flows.map(|flows| (flows.workflows.unwrap_or_default(), flows.choices)).unwrap_or_default();
    let runs: Vec<Rc<SessionWorkflow>> = runs.into_iter().map(Rc::new).collect();
    let agents: BTreeSet<&str> = runs.iter().flat_map(|run| &run.phases).flat_map(|phase| &phase.steps).filter_map(|step| step.agent.as_deref()).collect();
    let live = |task: &SessionTask| match task.kind.as_str() {
        "session" | "job" => true,
        // An agent of a workflow is that workflow's row.
        "agent" if agents.contains(task.id.as_str()) => false,
        kind => reply.choices.iter().any(|choice| choice.command == format!("/tasks stop {kind} {}", task.id)),
    };
    let (mut tasks, rest): (Vec<_>, Vec<_>) = reply.tasks.unwrap_or_default().into_iter().partition(live);
    let counts = GROUPS.map(|(kind, _)| tasks.iter().filter(|task| task.kind == kind).count());
    tasks.extend(rest);
    let (choices, tasks, flow_choices) = (Rc::new(reply.choices), Rc::new(tasks), Rc::new(flow_choices));
    let groups = GROUPS.iter().zip(counts).filter(|(_, count)| *count > 0).map(|((kind, label), count)| Row {
        label: format!("{label} · {count}").into(),
        target: Target { command: "/tasks", scope: Some(kind), choices: choices.clone(), tasks: tasks.clone(), workflows: Rc::default() },
        stop: None,
    });
    let runs_on = |run: &&Rc<SessionWorkflow>| {
        matches!(run.status.as_str(), "running" | "paused") || run.phases.iter().flat_map(|phase| &phase.steps).any(|step| step.agent.as_ref().is_some_and(|agent| !agent.is_empty()) && step.status == "running")
    };
    let flows = runs.iter().filter(runs_on).map(|run| {
        let stop = format!("/workflows stop {}", run.id);
        let first = std::iter::once(run.clone()).chain(runs.iter().filter(|other| !Rc::ptr_eq(other, run)).cloned());
        Row {
            label: format!("{} · {}", run.name, run.summary).into(),
            stop: flow_choices.iter().any(|choice| choice.command == stop).then_some(stop),
            target: Target { command: "/workflows", scope: None, choices: flow_choices.clone(), tasks: Rc::default(), workflows: Rc::new(first.collect()) },
        }
    });
    groups.chain(flows).collect()
}

pub enum Event {
    /// It closes; the message field has the focus again if `restore`.
    Close { restore: bool },
    Open(Target),
    /// Runs the command that stops a workflow.
    Stop(String),
}

/// The rows as buttons in a line that wraps.
pub struct Background {
    rows: Vec<(Row, FocusHandle)>,
    closed: bool,
}

impl EventEmitter<Event> for Background {}

impl Background {
    /// `rows` is not empty: with no work there is nothing to open.
    pub fn new(rows: Vec<Row>, window: &mut Window, cx: &mut Context<Background>) -> Background {
        let rows: Vec<_> = rows.into_iter().map(|row| (row, cx.focus_handle())).collect();
        for (_, focus) in &rows {
            cx.on_blur(focus, window, |this, window, cx| {
                if !this.rows.iter().any(|(_, focus)| focus.is_focused(window)) {
                    this.close(false, cx);
                }
            })
            .detach();
        }
        if let Some((_, first)) = rows.first() {
            let first = first.clone();
            window.defer(cx, move |window, cx| first.focus(window, cx));
        }
        Background { rows, closed: false }
    }

    fn close(&mut self, restore: bool, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.closed, true) {
            cx.emit(Event::Close { restore });
        }
    }

    fn key(&mut self, index: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        // Enter and Space are the button's own click.
        if event.keystroke.modifiers.modified() || !matches!(key, "left" | "right" | "up" | "down" | "escape" | "x") {
            return;
        }
        cx.stop_propagation();
        match key {
            "escape" => self.close(true, cx),
            "up" if index == 0 => self.close(true, cx),
            "x" => {
                if let Some(command) = self.rows[index].0.stop.clone().filter(|_| !event.is_held) {
                    cx.emit(Event::Stop(command));
                }
            }
            _ => {
                let back = matches!(key, "left" | "up");
                let next = if back { index.checked_sub(1) } else { Some(index + 1) }.and_then(|next| self.rows.get(next));
                let Some((row, focus)) = next else { return };
                // Sideways only between the kinds of task, which stand in one line.
                if matches!(key, "left" | "right") && (self.rows[index].0.target.scope.is_none() || row.target.scope.is_none()) {
                    return;
                }
                focus.focus(window, cx);
            }
        }
    }
}

impl Render for Background {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows.iter().enumerate().map(|(index, (row, focus))| {
            let target = row.target.clone();
            let button = Button::new(("work", index))
                .variant(Variant::Secondary)
                .size_of(Size::Sm)
                .label(row.label.clone())
                .track_focus(focus)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::Open(target.clone()))));
            div().min_w_0().max_w_full().on_key_down(cx.listener(move |this, event, window, cx| this.key(index, event, window, cx))).child(button)
        });
        div().id("background-work").role(Role::Group).aria_label("Background work").flex().flex_wrap().gap(px(4.)).max_h(px(128.)).overflow_y_scroll().py(px(4.)).children(rows)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    use super::*;
    use crate::ui::stage;

    fn reply(value: Value) -> SessionReply {
        serde_json::from_value(value).unwrap()
    }

    fn choice(command: &str) -> Value {
        json!({ "label": command, "command": command })
    }

    fn work() -> Vec<Row> {
        let tasks = reply(json!({
            "choices": [choice("/tasks stop shell 1"), choice("/tasks stop agent a1"), choice("/tasks stop agent a2")],
            "tasks": [
                { "kind": "shell", "id": "0", "summary": "done" },
                { "kind": "shell", "id": "1", "summary": "runs" },
                { "kind": "agent", "id": "a1", "summary": "of the workflow" },
                { "kind": "agent", "id": "a2", "summary": "runs" },
                { "kind": "job", "id": "j", "summary": "daily" },
            ],
        }));
        let run = |id: &str, status: &str, step: &str| {
            json!({ "id": id, "name": id, "summary": "1/2", "status": status, "description": "", "logs": [],
                "phases": [{ "title": "p", "summary": "", "steps": [{ "label": "s", "summary": "", "status": step, "agent": "a1" }] }] })
        };
        let flows = reply(json!({
            "choices": [choice("/workflows stop two")],
            "workflows": [run("one", "completed", "done"), run("two", "running", "running"), run("three", "failed", "running")],
        }));
        rows_of(tasks, Some(flows))
    }

    #[test]
    fn work_is_counted_by_kind_and_a_workflows_agent_is_the_workflows() {
        let rows = work();
        assert_eq!(rows.iter().map(|row| row.label.as_ref()).collect::<Vec<_>>(), ["Shells · 1", "Agents · 1", "Scheduled · 1", "two · 1/2", "three · 1/2"]);
        assert_eq!(rows[0].target.tasks.iter().map(|task| task.id.as_str()).collect::<Vec<_>>(), ["1", "a2", "j", "0", "a1"]);
        assert_eq!((rows[3].stop.as_deref(), rows[4].stop.as_deref()), (Some("/workflows stop two"), None));
        assert_eq!(rows[4].target.workflows.iter().map(|run| run.id.as_str()).collect::<Vec<_>>(), ["three", "one", "two"]);
        assert!(rows_of(SessionReply::default(), None).is_empty());
    }

    #[gpui_kit::test]
    fn the_arrows_walk_the_work_and_x_stops_a_workflow(cx: &mut TestAppContext) {
        let (_home, view, cx) = stage::open(cx, |window, cx| cx.new(|cx| Background::new(work(), window, cx)));
        let heard = Rc::<RefCell<Vec<String>>>::default();
        let hears = heard.clone();
        cx.update(|_, cx| {
            cx.subscribe(&view, move |_, event, _| {
                hears.borrow_mut().push(match event {
                    Event::Close { restore } => format!("close {restore}"),
                    Event::Open(target) => format!("open {} {:?}", target.command, target.scope),
                    Event::Stop(command) => command.clone(),
                })
            })
            .detach()
        });
        let at = |cx: &mut gpui_kit::VisualTestContext| cx.update(|window, cx| view.read(cx).rows.iter().position(|(_, focus)| focus.is_focused(window)));
        assert_eq!(at(cx), Some(0));
        cx.simulate_keystrokes("right right right");
        // Sideways stops at the last kind of task.
        assert_eq!(at(cx), Some(2));
        cx.simulate_keystrokes("x down x enter");
        assert_eq!(at(cx), Some(3));
        assert_eq!(heard.take(), ["/workflows stop two", "open /workflows None"]);
        cx.simulate_keystrokes("up up up up");
        assert_eq!(heard.take(), ["close true"]);
    }
}
