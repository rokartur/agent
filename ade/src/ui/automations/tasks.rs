//! Settings, Scheduled tasks (`automations-tasks.tsx`): prompts that run on a schedule or when a request arrives, each in
//! a session the user can open. The host keeps the tasks, decides when they are due and starts them.

use std::rc::Rc;

use ade_host::automations as host_automations;
use ade_host::automations::model::{Run, SettingsPatch, Task, TaskStatus, TaskView, Trigger, Upcoming, View};
use ade_host::ipc::{SessionAction, SessionReply};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Role, SharedString, Subscription, Window, div, relative};

use super::editor;
use super::model::{TaskForm, describe_offset, describe_trigger, folder_name, format_when, iso, local_input, parse_local, relative_time, thread_mode_label};
use super::parts::{self, Fails, KEY, act, clock, confirm, empty_note, failure_alert, group, head, now, quiet, row, row_main, row_title, run_list, section, told};
use super::webhooks;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::look;
use crate::look::page::px;
use crate::query::{self, Held};
use crate::ui::environments::parts::panel_text;
use crate::ui::kit::alert::{Alert, Tone as AlertTone};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::date_field::{DateEvent, DateField, DateState, Kind};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::tabular;
use crate::ui::kit::tooltip::tip;
use crate::ui::projects::raw::{alert, footer, heading, mono, small, small_button, status};

const HOUR: u64 = 3_600_000;
/// How far ahead the list of coming runs looks, and how many of them it shows.
const AHEAD: u64 = 7 * 24 * HOUR;
const SHOWN: usize = 10;

/// The chat the settings were opened from, which a task can be bound to.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenSession {
    pub id: String,
    pub title: String,
}

/// The section of the settings.
pub struct ScheduledTasks {
    /// The chat's folder, where a new task starts its sessions, and the command of its agent.
    project: String,
    agent: Vec<String>,
    session: Option<OpenSession>,
    schedules: Option<Entity<SessionSchedules>>,
    view: Held<View>,
    upcoming: Option<((u64, u64), Held<Vec<Upcoming>>, Subscription)>,
    /// The task whose runs show.
    expanded: Option<(String, Entity<TaskRuns>)>,
    failure: Option<SharedString>,
    _clock: gpui_kit::Task<()>,
    _watching: Subscription,
}

impl Fails for ScheduledTasks {
    fn set_failure(&mut self, failure: Option<SharedString>) {
        self.failure = failure;
    }
}

impl ScheduledTasks {
    pub fn new(project: Option<String>, agent: Vec<String>, session: Option<OpenSession>, cx: &mut Context<ScheduledTasks>) -> ScheduledTasks {
        let view = parts::view(cx);
        let schedules = session.clone().map(|session| cx.new(|_| SessionSchedules { session, jobs: None, detail: None, error: None, busy: false }));
        ScheduledTasks { project: project.unwrap_or_default(), agent, session, schedules, _watching: query::watch(&view, cx), view, upcoming: None, expanded: None, failure: None, _clock: clock(cx) }
    }

    /// The runs of the next days: asked again when the hour or a task changes, not each time the clock moves.
    fn ask_upcoming(&mut self, cx: &mut Context<ScheduledTasks>) {
        let Some(revision) = self.view.data(cx).map(|view| view.revision) else { return };
        let until = now().div_ceil(HOUR) * HOUR + AHEAD;
        if self.upcoming.as_ref().is_some_and(|(asked, ..)| *asked == (until, revision)) {
            return;
        }
        let held = query::query(format!("{KEY}/upcoming/{until}/{revision}"), move |app| host_automations::automations_upcoming(app, until), cx);
        let watching = query::watch(&held, cx);
        self.upcoming = Some(((until, revision), held, watching));
    }

    pub fn new_task(&mut self, window: &mut Window, cx: &mut Context<ScheduledTasks>) {
        let form = TaskForm::empty(&self.project, self.agent.clone());
        self.edit(form, window, cx);
    }

    fn edit(&mut self, form: TaskForm, window: &mut Window, cx: &mut Context<ScheduledTasks>) {
        let has_workflows = self.view.data(cx).is_some_and(|view| view.settings.workflows);
        editor::open(form, self.session.clone(), has_workflows, cx.entity(), window, cx);
    }

    fn expand(&mut self, task: &Task, cx: &mut Context<ScheduledTasks>) {
        let page = cx.entity();
        let (id, title) = (task.id.clone(), task.title.clone());
        let runs = cx.new(|cx| TaskRuns::new(&id, title, page, cx));
        self.expanded = Some((id, runs));
        cx.notify();
    }

    fn ask_delete(&self, task: &Task, window: &mut Window, cx: &mut Context<ScheduledTasks>) {
        let about = if matches!(task.trigger, Trigger::Webhook { .. }) {
            "Its address stops working at once and its deliveries are removed. Sessions it started stay."
        } else {
            "It stops running. Sessions it started stay."
        };
        let (page, id) = (cx.entity(), task.id.clone());
        let delete = move |_: &mut Window, cx: &mut App| {
            let id = id.clone();
            let deleting = act(&page, "Deleting the task", move |app| host_automations::automation_task_delete(app, id), cx);
            cx.spawn(async move |_| deleting.await.is_ok())
        };
        confirm(format!("Delete {}?", task.title), about, "Delete task", delete, window, cx);
    }

    fn task(&self, at: usize, view: &TaskView, cx: &mut Context<ScheduledTasks>) -> AnyElement {
        let (task, now) = (&view.task, now());
        let hook = matches!(task.trigger, Trigger::Webhook { .. });
        let due = task.enabled && view.next_run_at.is_some();
        let page = cx.entity();
        let mut about = describe_trigger(&task.trigger);
        about.extend(task.workflow.iter().filter(|workflow| !workflow.is_empty()).map(|workflow| format!(" · workflow {workflow}")));
        if !task.project.is_empty() {
            about.push_str(&format!(" · {}", folder_name(&task.project)));
        }
        if task.thread_mode != Default::default() {
            about.push_str(&format!(" · {}", thread_mode_label(task.thread_mode).to_lowercase()));
        }
        let warns = view.blocked.is_some() && task.enabled;
        let failed = task.last_error.clone().filter(|error| !error.is_empty());
        let last = last_run(task).map(|(label, tone)| {
            let badge = div().id(("last-run", at)).child(Badge::new(("last", at), label).tone(tone).small());
            match &failed {
                Some(error) => tip(badge, error.clone().into()).into_any_element(),
                None => badge.into_any_element(),
            }
        });
        let active = (view.active_runs > 0).then(|| {
            let label = if view.active_runs == 1 { "1 run active".to_string() } else { format!("{} runs active", view.active_runs) };
            Badge::new(("active", at), label).tone(Tone::Info).small()
        });
        let ran = task.last_run_at.map(|last| quiet(format!("Ran {} · {} in all", relative_time(last, now), task.run_count), cx));
        let badges = div().flex().flex_wrap().items_center().gap(px(6.)).mt(px(4.)).children(last).children(active).children(ran);
        let words = div()
            .child(row_title(task.title.clone()))
            .child(quiet(about, cx))
            .child(told(next_run_text(view, now), warns.then_some(|look| look.warning), cx))
            .child(badges)
            .children(failed.filter(|_| matches!(task.last_status, TaskStatus::Failed)).map(|error| told(error, Some(|look| look.danger), cx)));
        let enable = {
            let (page, id) = (page.clone(), task.id.clone());
            Switch::new(("enabled", at), task.enabled).name(format!("{} enabled", task.title)).on_change(move |on, _, cx| {
                let id = id.clone();
                act(&page, if on { "Resuming the task" } else { "Pausing the task" }, move |app| host_automations::automation_task_enable(app, id, on), cx).detach();
            })
        };
        // What a button does with this task.
        let on = |act: fn(&mut ScheduledTasks, &TaskView, &mut Window, &mut Context<ScheduledTasks>)| {
            let view = view.clone();
            cx.listener(move |page: &mut ScheduledTasks, _: &gpui_kit::ClickEvent, window, cx| act(page, &view, window, cx))
        };
        let button = |id: &'static str, label: SharedString| small_button((id, at), label, Variant::Ghost);
        let mut buttons = vec![
            button("run", "Run now".into())
                .disabled(view.blocked.is_some() || hook || matches!(task.trigger, Trigger::Opened { .. }))
                .on_click(on(|page, view, _, cx| {
                    page.expand(&view.task, cx);
                    let (id, entity) = (view.task.id.clone(), cx.entity());
                    cx.defer(move |cx| act(&entity, "Starting the task", move |app| host_automations::automation_task_run(app, id), cx).detach());
                }))
                .into_any_element(),
        ];
        if !hook {
            buttons.push(
                button("postpone", tr("Postpone…", cx))
                    .disabled(!due)
                    .on_click(on(|page, view, window, cx| {
                        page.failure = None;
                        let entity = cx.entity();
                        postpone(
                            &view.task.title,
                            view.next_run_at,
                            {
                                let id = view.task.id.clone();
                                move |at, _, cx| {
                                    let id = id.clone();
                                    act(&entity, "Postponing the run", move |app| host_automations::automation_task_postpone(app, id, at), cx)
                                }
                            },
                            window,
                            cx,
                        );
                    }))
                    .into_any_element(),
            );
            buttons.push(
                button("skip", tr("Skip next", cx))
                    .disabled(!due)
                    .on_click(on(|_, view, _, cx| {
                        let (id, entity) = (view.task.id.clone(), cx.entity());
                        cx.defer(move |cx| act(&entity, "Skipping the run", move |app| host_automations::automation_task_skip(app, id), cx).detach());
                    }))
                    .into_any_element(),
            );
        }
        let is_open = self.expanded.as_ref().is_some_and(|(id, _)| *id == task.id);
        buttons.push(
            button("runs", "Runs".into())
                .on_click(on(|page, view, _, cx| {
                    if page.expanded.as_ref().is_some_and(|(id, _)| *id == view.task.id) {
                        page.expanded = None;
                        cx.notify();
                    } else {
                        page.expand(&view.task, cx);
                    }
                }))
                .into_any_element(),
        );
        if hook {
            buttons.push(button("address", "Address".into()).on_click(on(|_, view, window, cx| webhooks::address(&view.task, window, cx))).into_any_element());
            buttons.push(button("deliveries", "Deliveries".into()).on_click(on(|_, view, window, cx| webhooks::deliveries(&view.task, window, cx))).into_any_element());
        }
        buttons.push(div().flex_1().into_any_element());
        buttons.push(match TaskForm::of(task, view.has_secret).filter(|_| !task.id.starts_with("wf-")) {
            Some(form) => button("edit", "Edit".into()).on_click(cx.listener(move |page, _, window, cx| page.edit(form.clone(), window, cx))).into_any_element(),
            None => quiet("Edit in Workflows → Definitions", cx).into_any_element(),
        });
        buttons.push(button("delete", "Delete".into()).on_click(on(|page, view, window, cx| page.ask_delete(&view.task, window, cx))).into_any_element());
        let actions = div().flex().flex_wrap().items_center().gap(px(4.)).mx(px(-8.)).children(buttons);
        let runs = self.expanded.as_ref().filter(|_| is_open).map(|(_, runs)| div().mx(px(-16.)).mb(px(-12.)).border_t_1().border_color(look(cx).border).child(runs.clone()));
        row().id(("task", at)).role(Role::Group).aria_label(task.title.clone()).child(row_main(words, Some(enable.into_any_element()))).child(actions).children(runs).into_any_element()
    }

    fn listed(&self, view: &View, cx: &App) -> Option<Div> {
        let runs = self.upcoming.as_ref().and_then(|(_, held, _)| held.data(cx)).filter(|runs| !runs.is_empty())?;
        let title = |id: &str| view.tasks.iter().find(|task| task.task.id == id).map(|task| task.task.title.clone()).unwrap_or_default();
        let lines = runs.iter().take(SHOWN).enumerate().map(|(at, run)| {
            crate::look::text(div(), 400, 16., 24.)
                .id(("coming", at))
                .role(Role::ListItem)
                .flex()
                .gap(px(8.))
                .child(div().data("tag", "time").data("datetime", iso(run.at)).flex_none().font_features(tabular()).child(format_when(run.at)))
                .child(div().min_w_0().truncate().child(title(&run.task)))
        });
        let list = div().id("coming").role(Role::List).aria_label(tr("Upcoming runs", cx)).children(lines);
        // No count: the host lists only the first runs of a task that starts every few minutes.
        let more = (runs.len() > SHOWN).then(|| quiet(tr("More runs follow in the next 7 days.", cx), cx));
        Some(group([row().child(heading(3, tr("Upcoming runs", cx), crate::look::text(div(), 400, 16., 24.))).child(list).children(more).into_any_element()], cx))
    }

    fn receiving(&self, view: &View, cx: &mut Context<ScheduledTasks>) -> Div {
        const RECEIVE: &str = "Receive webhooks on this computer";
        let hooks = view.tasks.iter().any(|task| matches!(task.task.trigger, Trigger::Webhook { .. }));
        let page = cx.entity();
        let words = div()
            .child(row_title(RECEIVE))
            .child(quiet("Listens on 127.0.0.1 only, so programs on this computer can start a webhook task. Nothing outside it can reach the address unless you forward a port to it yourself.", cx))
            .child(listener(view, hooks, cx));
        let switch = Switch::new("webhooks", view.settings.webhooks).name(RECEIVE).disabled(view.webhook_denial.is_some()).on_change(move |on, _, cx| {
            let patch = SettingsPatch { webhooks: Some(on), ..SettingsPatch::default() };
            act(&page, if on { "Turning webhooks on" } else { "Turning webhooks off" }, move |app| host_automations::automation_settings(app, patch), cx).detach();
        });
        group([row().child(row_main(words, Some(switch.into_any_element()))).into_any_element()], cx)
    }
}

/// The badge of a task's last run; none before the first.
fn last_run(task: &Task) -> Option<(&'static str, Tone)> {
    match task.last_status {
        TaskStatus::Never => None,
        TaskStatus::Failed => Some(("Last run failed", Tone::Danger)),
        TaskStatus::Succeeded => Some(("Last run done", Tone::Success)),
        TaskStatus::Running => Some(("Running", Tone::Info)),
        _ => Some(("Queued", Tone::Info)),
    }
}

/// When the task runs next, or why it does not.
pub fn next_run_text(view: &TaskView, now: u64) -> String {
    let task = &view.task;
    if !task.enabled {
        return "Paused".into();
    }
    match (&view.blocked, &task.trigger, view.next_run_at) {
        (Some(blocked), ..) if !blocked.is_empty() => blocked.clone(),
        (_, Trigger::Webhook { .. }, _) => "Runs when a request arrives".into(),
        (_, Trigger::Once { .. }, None) => "Has run".into(),
        (_, _, None) => "No next run".into(),
        (_, _, Some(next)) => format!("Next {}, {}", relative_time(next, now), format_when(next)),
    }
}

fn listener(view: &View, hooks: bool, cx: &App) -> AnyElement {
    if let Some(denial) = &view.webhook_denial {
        return told(panel_text("denial", denial.clone(), cx), None, cx).into_any_element();
    }
    if let Some(error) = &view.listener.error {
        return told(format!("Not listening. {error}"), Some(|look| look.danger), cx).id("listener").role(Role::Alert).into_any_element();
    }
    if view.listener.running {
        let origin = mono(div(), cx).child(view.listener.origin.clone().unwrap_or_default());
        return told("Listening at", Some(|look| look.success), cx).flex().flex_wrap().gap(px(4.)).child(origin).into_any_element();
    }
    if !view.settings.webhooks && hooks {
        return told("Off. Webhook tasks do not run until it is on.", Some(|look| look.warning), cx).into_any_element();
    }
    told("Off", None, cx).into_any_element()
}

impl Render for ScheduledTasks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ScheduledTasks>) -> impl IntoElement {
        self.ask_upcoming(cx);
        let view = self.view.data(cx).cloned();
        let hours = view.as_ref().map(|view| format!(", on this computer's time ({})", describe_offset(view.utc_offset_minutes))).unwrap_or_default();
        let about = format!(
            "A task sends its prompt to a session on a schedule, or when a webhook arrives. Tasks run while Agent is open{hours}. A time that passed while it was closed runs once when it opens."
        );
        let new = small_button("new-task", "New task", Variant::Secondary).disabled(view.is_none()).on_click(cx.listener(|page, _, window, cx| page.new_task(window, cx)));
        let unread = self.view.error(cx).map(|error| {
            Alert::new("unread", AlertTone::Danger).title("The tasks could not be read").description(div().child(format!("{error} Nothing runs and nothing is overwritten until the file reads.")))
        });
        let tasks = view.as_ref().map(|view| {
            if view.tasks.is_empty() {
                return group([empty_note("No tasks yet. Make one to run a prompt every morning, every hour, or when another program calls its address.", cx)], cx);
            }
            let rows: Vec<AnyElement> = view.tasks.iter().enumerate().map(|(at, task)| self.task(at, task, cx)).collect();
            group(rows, cx)
        });
        let coming = view.as_ref().and_then(|view| self.listed(view, cx));
        let receiving = view.as_ref().map(|view| self.receiving(view, cx));
        let page = section("scheduled-tasks", "Scheduled tasks")
            .child(head(Some("Scheduled tasks"), about, vec![new], cx))
            .children(unread)
            .children(failure_alert(self.failure.clone(), &cx.entity()))
            .children(tasks)
            .children(coming)
            .children(receiving);
        div().flex().flex_col().gap(px(16.)).child(page).children(self.schedules.clone())
    }
}

/// The runs of the task whose row is open.
struct TaskRuns {
    title: String,
    page: Entity<ScheduledTasks>,
    runs: Held<Vec<Run>>,
    _watching: Subscription,
    _clock: gpui_kit::Task<()>,
}

impl TaskRuns {
    fn new(task: &str, title: String, page: Entity<ScheduledTasks>, cx: &mut Context<TaskRuns>) -> TaskRuns {
        let runs = parts::runs(Some(task), cx);
        TaskRuns { title, page, _watching: query::watch(&runs, cx), runs, _clock: clock(cx) }
    }
}

impl Render for TaskRuns {
    fn render(&mut self, _: &mut Window, cx: &mut Context<TaskRuns>) -> impl IntoElement {
        if let Some(error) = self.runs.error(cx) {
            return empty_note(format!("The runs could not be read. {error}"), cx);
        }
        let Some(runs) = self.runs.data(cx) else { return empty_note("Reading the runs…", cx) };
        let page = self.page.clone();
        let cancel = move |run: &Run, _: &mut Window, cx: &mut App| {
            let id = run.id.clone();
            act(&page, "Stopping the run", move |app| host_automations::workflow_run_cancel(app, id, None), cx).detach();
        };
        run_list(runs, now(), format!("Runs of {}", self.title), "It has not run yet.", Rc::new(cancel), cx)
    }
}

type Move = Rc<dyn Fn(u64, &mut Window, &mut App) -> gpui_kit::Task<Result<View, SharedString>>>;

/// Moves the next run of a task once; its schedule stays.
pub fn postpone(title: &str, next: Option<u64>, run: impl Fn(u64, &mut Window, &mut App) -> gpui_kit::Task<Result<View, SharedString>> + 'static, window: &mut Window, cx: &mut App) {
    let title = tr_with("Postpone {title}", &[("title", &title)], cx);
    let view = cx.new(|cx| {
        let at = cx.new(|cx| DateState::new(Kind::DateTime, &local_input(next.unwrap_or_else(now) + HOUR), cx));
        cx.subscribe_in(&at, window, |postpone: &mut Postpone, _, event, window, cx| match event {
            DateEvent::Change => cx.notify(),
            DateEvent::Enter => postpone.run(window, cx),
        })
        .detach();
        Postpone { at, run: Rc::new(run), error: None, handle: None }
    });
    let (content, name) = (view.clone(), title.clone());
    let handle = Dialog::new(move |handle, _, cx| div().child(Header::new(handle).title(title.clone()).description(tr("Only the next run moves.", cx))).child(body().child(content.clone())))
        .name(name)
        .w(px(416.))
        .max_w(relative(0.96))
        .open(window, cx);
    view.update(cx, |view, _| view.handle = Some(handle));
}

struct Postpone {
    at: Entity<DateState>,
    run: Move,
    error: Option<SharedString>,
    handle: Option<Handle>,
}

impl Postpone {
    fn close(&self, window: &mut Window, cx: &mut Context<Postpone>) {
        if let Some(handle) = self.handle.clone() {
            window.defer(cx, move |window, cx| handle.close(window, cx));
        }
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Postpone>) {
        let Some(at) = parse_local(&self.at.read(cx).value()) else { return };
        self.error = None;
        let run = self.run.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(moving) = cx.update(|window, cx| run(at, window, cx)) else { return };
            let moved = moving.await;
            let _ = this.update_in(cx, |postpone, window, cx| match moved {
                Ok(_) => postpone.close(window, cx),
                Err(error) => {
                    postpone.error = Some(format!("Postponing the run failed. {error}").into());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for Postpone {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Postpone>) -> impl IntoElement {
        let is_time = parse_local(&self.at.read(cx).value()).is_some();
        let zone = jiff::tz::TimeZone::system().iana_name().unwrap_or("UTC").to_string();
        let error = if is_time { self.error.clone() } else { Some(tr("Pick the day and time.", cx)) };
        let field = DateField::new(&self.at, tr_with("New time, on this computer ({zone})", &[("zone", &zone)], cx)).labelled().error(error);
        let cancel = Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(cx.listener(|postpone, _, window, cx| postpone.close(window, cx)));
        let run = Button::new("postpone").label(tr("Postpone", cx)).disabled(!is_time).on_click(cx.listener(|postpone, _, window, cx| postpone.run(window, cx)));
        div().flex().flex_col().gap(px(12.)).child(field).child(footer().child(cancel).child(run))
    }
}

/// The prompts a running session has scheduled for itself. The program of the session is asked only on demand: its
/// schedule must never become a second one that lasts.
struct SessionSchedules {
    session: OpenSession,
    jobs: Option<SessionReply>,
    detail: Option<(String, String)>,
    error: Option<SharedString>,
    busy: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    List,
    Show,
    Stop,
}

impl SessionSchedules {
    fn command(operation: Operation, id: &str) -> String {
        match operation {
            Operation::List => "/tasks".into(),
            Operation::Show => format!("/tasks show job {id}"),
            Operation::Stop => format!("/tasks stop job {id}"),
        }
    }

    fn offers(&self, operation: Operation, id: &str) -> bool {
        let command = SessionSchedules::command(operation, id);
        self.jobs.as_ref().is_some_and(|jobs| jobs.choices.iter().any(|choice| choice.command == command))
    }

    fn ask(&mut self, operation: Operation, id: String, cx: &mut Context<SessionSchedules>) {
        if self.busy {
            return;
        }
        (self.busy, self.error) = (true, None);
        cx.notify();
        let (session, command) = (self.session.id.clone(), SessionSchedules::command(operation, &id));
        let asking = host::call(move |app| ade_host::ipc::session_action(app, session, SessionAction::Command, command), cx);
        cx.spawn(async move |this, cx| {
            let reply = asking.await;
            let _ = this.update(cx, |schedules, cx| {
                schedules.busy = false;
                cx.notify();
                let failed = match reply {
                    Ok(reply) if operation == Operation::Show => return schedules.detail = Some((id, reply.text)),
                    Ok(reply) if reply.tasks.is_some() => {
                        (schedules.jobs, schedules.detail) = (Some(reply), None);
                        return;
                    }
                    Ok(reply) if reply.text.is_empty() => "This session does not provide schedules.".into(),
                    Ok(reply) => reply.text,
                    Err(error) => error,
                };
                (schedules.jobs, schedules.detail, schedules.error) = (None, None, Some(failed.into()));
            });
        })
        .detach();
    }
}

/// The program numbers its scheduled prompts `cr-1`, `cr-2`.
fn is_schedule(id: &str) -> bool {
    id.strip_prefix("cr-").is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
}

impl Render for SessionSchedules {
    fn render(&mut self, _: &mut Window, cx: &mut Context<SessionSchedules>) -> impl IntoElement {
        let about = format!("Scheduled prompts and wakeups in {} expire when its process exits.", self.session.title);
        let label = if self.jobs.is_some() { "Refresh schedules" } else { "Show schedules" };
        let list = small_button("schedules", label, Variant::Secondary).disabled(self.busy).on_click(cx.listener(|schedules, _, _, cx| schedules.ask(Operation::List, String::new(), cx)));
        let entries: Option<Vec<(String, String)>> = self
            .jobs
            .as_ref()
            .and_then(|jobs| jobs.tasks.as_ref())
            .map(|tasks| tasks.iter().filter(|task| task.kind == "job" && is_schedule(&task.id)).map(|task| (task.id.clone(), task.summary.clone())).collect());
        let is_empty = entries.as_ref().is_some_and(Vec::is_empty);
        let rows = entries.into_iter().flatten().enumerate().map(|(at, (id, summary))| {
            let buttons = [(Operation::Show, "View"), (Operation::Stop, "Cancel")].into_iter().filter(|(operation, _)| self.offers(*operation, &id)).map(|(operation, label)| {
                let of = id.clone();
                small_button((label, at), format!("{label} {id}"), Variant::Ghost).disabled(self.busy).on_click(cx.listener(move |schedules, _, _, cx| schedules.ask(operation, of.clone(), cx)))
            });
            let buttons: Vec<Button> = buttons.collect();
            let detail = self.detail.as_ref().filter(|(shown, _)| *shown == id).map(|(_, detail)| mono(small(div()), cx).child(detail.clone()));
            div().py(px(8.)).child(small(div()).flex().flex_wrap().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(summary)).children(buttons)).children(detail)
        });
        let rows: Vec<Div> = rows.collect();
        section("session-schedules", "Session schedules")
            .child(head(Some("Session schedules"), about, vec![list], cx))
            .children(self.error.clone().map(|error| alert("schedules-failed", error, cx).text_color(look(cx).foreground)))
            .children(is_empty.then(|| status("no-schedules", "No scheduled prompts in this session.")))
            .children(rows)
    }
}

/// The text of a legend or a label over a group of fields.
pub fn field_label(label: impl Into<SharedString>) -> Div {
    crate::look::text(div(), 500, 14., 20.).child(label.into())
}

#[cfg(test)]
mod tests {
    use super::super::model::tests::task;
    use super::*;

    fn seen(trigger: Trigger) -> TaskView {
        TaskView { task: task(trigger), next_run_at: None, blocked: None, has_secret: false, active_runs: 0 }
    }

    #[test]
    fn a_task_says_when_it_runs_next_or_why_not() {
        let once = seen(Trigger::Once { run_at: 0 });
        assert_eq!(next_run_text(&once, 0), "Has run");
        let mut hourly = seen(Trigger::Interval { every_ms: HOUR });
        assert_eq!(next_run_text(&hourly, 0), "No next run");
        hourly.next_run_at = Some(HOUR);
        assert!(next_run_text(&hourly, 0).starts_with("Next in 1 h"), "{}", next_run_text(&hourly, 0));
        hourly.blocked = Some("Workflows are off.".into());
        assert_eq!(next_run_text(&hourly, 0), "Workflows are off.");
        hourly.task.enabled = false;
        assert_eq!(next_run_text(&hourly, 0), "Paused");
    }

    #[test]
    fn only_the_scheduled_prompts_of_a_session_are_listed() {
        assert!(is_schedule("cr-12"));
        assert!(!is_schedule("cr-"));
        assert!(!is_schedule("cr-1a"));
        assert!(!is_schedule("bash-1"));
    }
}
