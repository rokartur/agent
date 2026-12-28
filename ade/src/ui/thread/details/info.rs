//! What the card of thread details shows of a session beside its folder: servers, tasks, context, speed, automations
//! and limits, and how busy this machine is (`thread-details-info.tsx`, `thread-load.tsx`, `thread-limits.tsx`). Ported
//! from T3 Code (ThreadServersPanel.tsx, ThreadDetailsTasks.tsx, ThreadAutomationsPanel.tsx and
//! ThreadDetailsMachineLoad.tsx at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;
use std::time::Duration;

use ade_core::event::PlanEntry;
use ade_host::automations::model::{Task as Automation, TaskStatus, TaskView, Trigger, View};
use ade_host::browser::{LocalServer, browser_servers, stop_browser_server};
use ade_host::diagnostics::pressure::PressureKind;
use ade_host::providers::{self, SessionLimits};
use ade_host::settings::{MachineLoad, Space, thread_machine_load};
use ade_host::usage::UsageLimitWindow;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, Entity, FontWeight, Render, Role, SharedString, Subscription, Task, Window, div, px};

use super::parts::{Lists, hover, icon_action, more_row, pill, row, section, small, stop_action, tip};
use crate::host;
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held, Query};
use crate::ui::automations::model::{describe_trigger, relative_time};
use crate::ui::diagnostics::pressure::{self, Local};
use crate::ui::icons::icon;
use crate::ui::kit::motion::Turning;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{tabular, unseen};
use crate::ui::nav::{self, Go, Page};
use crate::ui::thread::agents::{Pace, last_pace};
use crate::ui::thread::controls::plain_button;
use crate::ui::thread::conversation::{Changed, Conversation};
use crate::ui::thread::rows::Body;
use crate::ui::thread::times;
use crate::ui::usage::plan;
use crate::ui::usage::quota::ThreadQuota;
use crate::ui::usage::rows::{self as shared, LimitRows, OpenUsage, Tone, UsageRow, card_limit, machine_bytes, space_percent, usage_rows};

/// Asks `held` again every so often while the view that keeps the task shows.
fn poll<T: Send + 'static, V: 'static>(held: &Held<T>, every: Duration, cx: &mut Context<V>) -> Task<()> {
    let held: gpui_kit::WeakEntity<Query<T>> = held.downgrade();
    cx.spawn(async move |_, cx| {
        loop {
            cx.background_executor().timer(every).await;
            if held.update(cx, |held, cx| held.refetch(cx)).is_err() {
                return;
            }
        }
    })
}

const SERVERS_SHOWN: usize = 4;

/// The servers that listen in the session's folder, four at a time.
pub struct Servers {
    session: String,
    held: Held<Vec<LocalServer>>,
    picked: Option<Picked>,
    shown: usize,
    stopping: bool,
    issue: Option<SharedString>,
    lists: Lists,
    _poll: Task<()>,
    _watched: Subscription,
}

/// The server that is asked about before it is stopped.
#[derive(Clone)]
struct Picked {
    port: u16,
    command: String,
    pid: u32,
    started: u64,
}

impl Servers {
    pub fn new(session: &str, lists: Lists, cx: &mut Context<Servers>) -> Servers {
        let of = session.to_string();
        let held = query::query(
            // The browser's start page keeps its own list of them under the shorter key.
            format!("browser-servers/{session}/details"),
            move |app| {
                let id = of.clone();
                async move { browser_servers(app.state(), id).await }
            },
            cx,
        )
        .fresh_for(Duration::from_secs(5), cx);
        let watched = query::watch(&held, cx);
        let poll = poll(&held, Duration::from_secs(5), cx);
        Servers { session: session.into(), held, picked: None, shown: SERVERS_SHOWN, stopping: false, issue: None, lists, _poll: poll, _watched: watched }
    }

    fn stop(&mut self, server: Picked, cx: &mut Context<Servers>) {
        self.stopping = true;
        cx.notify();
        let id = self.session.clone();
        let stopped = host::call(move |app| async move { stop_browser_server(app.state(), id, server.port, server.pid, server.started).await }, cx);
        cx.spawn(async move |this, cx| {
            let stopped = stopped.await;
            let _ = this.update(cx, |this, cx| {
                (this.stopping, this.picked, this.issue) = (false, None, stopped.err().map(Into::into));
                this.held.update(cx, |held, cx| held.refetch(cx));
                cx.notify();
            });
        })
        .detach();
    }

    fn line(&self, server: &LocalServer, cx: &mut Context<Servers>) -> AnyElement {
        let look = look(cx);
        let (muted, words) = (look.text_muted, fade(look.foreground, 0.85));
        let (port, url) = (server.port, format!("http://localhost:{}", server.port));
        let names = div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_col()
            .gap(px(2.))
            .when(server.pid.is_some(), |names| names.pr(px(24.)))
            .child(text(div(), 500, 14., 16.).truncate().text_color(words).child(format!("localhost:{port}")))
            .child(small(div(), cx).font_weight(FontWeight::NORMAL).line_height(px(16.)).truncate().child(server.command.clone()));
        let open = row("open", format!("Open {url}"), cx)
            .h(px(48.))
            .child(icon("globe", 16.).text_color(muted))
            .child(names)
            .on_click(move |_, window, cx| nav::go(Go::Browser { url: Some(url.clone()), remember: true }, window, cx));
        let stop = server.pid.map(|pid| {
            let picked = Picked { port, command: server.command.clone(), pid, started: server.started.unwrap_or_default() };
            let me = cx.weak_entity();
            stop_action(format!("Stop server on port {port}"), self.stopping, cx, move |_, _, cx| {
                let _ = me.update(cx, |this, cx| {
                    (this.picked, this.issue) = (Some(picked.clone()), None);
                    cx.notify();
                });
            })
        });
        let line = div().id(("server", port as usize)).group("row").relative().flex().items_center().rounded(radius::LG).role(Role::ListItem).aria_label(format!("localhost:{port}"));
        line.child(tip("Open in the browser panel", cx).on(div().id("tip").w_full().child(open))).children(stop).into_any_element()
    }
}

impl Render for Servers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Servers>) -> impl IntoElement {
        let servers = self.held.data(cx).cloned().unwrap_or_default();
        if servers.is_empty() && self.issue.is_none() {
            return div();
        }
        let hidden = servers.len().saturating_sub(self.shown);
        let mut lines: Vec<AnyElement> = servers.iter().take(self.shown).map(|server| self.line(server, cx)).collect();
        // The first four count for the card's height, the ones asked for do not.
        let more = lines.split_off(lines.len().min(SERVERS_SHOWN));
        let more = (!more.is_empty()).then(|| self.lists.count(div().flex().flex_col().children(more)));
        let list = div().id("list").role(Role::List).flex().flex_col().children(lines).children(more);
        let rest = (servers.len() > SERVERS_SHOWN).then(|| {
            more_row(
                hidden.min(SERVERS_SHOWN),
                cx,
                cx.listener(move |this, _, _, cx| {
                    this.shown = if hidden > 0 { this.shown + SERVERS_SHOWN } else { SERVERS_SHOWN };
                    cx.notify();
                }),
            )
        });
        let danger = look(cx).danger;
        let ask = self.picked.clone().map(|picked| {
            let question = format!("Stop {} on port {}?", picked.command, picked.port);
            let cancel = pill("cancel", "Cancel", false, cx).disabled(self.stopping).on_click(cx.listener(|this, _, _, cx| {
                this.picked = None;
                cx.notify();
            }));
            let stop = pill("stop-server", "Stop server", true, cx).disabled(self.stopping).on_click(cx.listener(move |this, _, _, cx| this.stop(picked.clone(), cx)));
            let buttons = div().flex().justify_end().gap(px(4.)).pt(px(4.)).child(cancel).child(stop);
            text(div(), 500, 12., 16.).id("confirm").role(Role::Group).aria_label("Confirm stopping server").px(px(10.)).pt(px(4.)).child(question).child(buttons)
        });
        let issue = self.issue.clone().map(|issue| text(div(), 500, 12., 16.).id("issue").role(Role::Alert).aria_label(issue.clone()).px(px(10.)).text_color(danger).child(issue));
        div().child(section("Servers", Some("Servers".into()), Vec::new(), cx).child(list).children(rest).children(ask).children(issue))
    }
}

/// The step a card shows while the list is folded: the running one, else the next.
fn current(entries: &[PlanEntry]) -> Option<&PlanEntry> {
    entries.iter().find(|entry| entry.status == "in_progress").or_else(|| entries.iter().find(|entry| entry.status != "completed"))
}

/// The agent's latest task list; folded, or in a short card, it keeps only the current step.
pub struct Tasks {
    conversation: Entity<Conversation>,
    entries: Vec<PlanEntry>,
    pub compact: bool,
    expanded: bool,
    lists: Lists,
    _heard: Subscription,
}

impl Tasks {
    pub fn new(conversation: Entity<Conversation>, lists: Lists, cx: &mut Context<Tasks>) -> Tasks {
        let heard = cx.subscribe(&conversation, |this: &mut Tasks, _, _: &Changed, cx| this.read(cx));
        let mut this = Tasks { conversation, entries: Vec::new(), compact: false, expanded: false, lists, _heard: heard };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Tasks>) {
        let rows = &self.conversation.read(cx).shown.thread.rows;
        let entries = rows.iter().find_map(|row| if let Body::Plan(entries) = &row.body { Some(entries.as_slice()) } else { None }).unwrap_or_default();
        if entries != self.entries {
            self.entries = entries.to_vec();
            cx.notify();
        }
    }
}

impl Render for Tasks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Tasks>) -> impl IntoElement {
        if self.entries.is_empty() {
            return div();
        }
        let look = look(cx);
        let (muted, success, info, strong) = (look.text_muted, look.success, look.info, look.foreground);
        let total = self.entries.len();
        let done = self.entries.iter().filter(|entry| entry.status == "completed").count();
        let now = current(&self.entries);
        let count = small(div(), cx).flex_none().font_features(tabular()).when(done == total, |count| count.text_color(success)).child(format!("{done}/{total}"));
        if self.compact {
            let words = now.map_or_else(|| "All done".to_string(), |entry| entry.content.clone());
            let line = text(div(), 500, 12., 16.).flex().h(px(24.)).min_w_0().items_center().gap(px(8.)).px(px(10.));
            let line = line.child(div().flex_none().text_color(muted).child("Tasks")).child(div().min_w_0().flex_1().truncate().text_color(fade(strong, 0.8)).child(words)).child(count);
            return div().child(section("Tasks", None, Vec::new(), cx).child(line));
        }
        let expanded = self.expanded;
        let over = hover(cx);
        let fold = plain_button("fold", format!("{} tasks, {done} of {total} completed", if expanded { "Collapse" } else { "Expand" }))
            .aria_expanded(expanded)
            .flex()
            .h(px(24.))
            .items_center()
            .gap(px(4.))
            .rounded(radius::MD)
            .px(px(6.))
            .text_color(muted)
            .hover(move |button| button.bg(over))
            .child(count)
            .child(Turning::new("tasks turn", icon("chevron-down", 12.), if expanded { 0. } else { -0.25 }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.expanded = !this.expanded;
                cx.notify();
            }));
        let step = |index: usize, entry: &PlanEntry| {
            let (label, glyph, mark, words) = match entry.status.as_str() {
                "completed" => ("Completed", "check", success, fade(muted, 0.7)),
                "in_progress" => ("Running", "circle-dot", info, fade(strong, 0.9)),
                _ => ("Pending", "circle", fade(muted, 0.4), muted),
            };
            let mark = div().flex().flex_none().h(px(16.)).items_center().text_color(mark).child(icon(glyph, 14.));
            let line = div().id(("step", index)).role(Role::ListItem).aria_label(format!("{label}: {}", entry.content));
            line.relative()
                .flex()
                .min_w_0()
                .items_start()
                .gap(px(8.))
                .px(px(10.))
                .py(px(4.))
                .child(mark)
                .child(unseen(format!("{label}: ")))
                .child(div().min_w_0().flex_1().text_color(words).child(entry.content.clone()))
        };
        let shown: Vec<_> = if expanded { self.entries.iter().enumerate().map(|(index, entry)| step(index, entry)).collect() } else { now.map(|entry| step(0, entry)).into_iter().collect() };
        let nothing = (!expanded && now.is_none()).then(|| div().px(px(10.)).py(px(4.)).text_color(fade(muted, 0.7)).child("All done"));
        let list = text(div(), 400, 12., 16.).id("list").role(Role::List).flex().flex_col().children(nothing).children(shown);
        let list = self.lists.count(ScrollArea::plain("tasks", ScrollbarAxis::Vertical).max_h(px(192.)).child(list));
        div().child(section("Tasks", Some("Tasks".into()), vec![fold.into_any_element()], cx).child(list))
    }
}

/// "1,234,567".
fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let head = digits.len() % 3;
    let groups = digits.as_bytes()[head..].chunks(3).map(|group| std::str::from_utf8(group).unwrap());
    digits.get(..head).filter(|head| !head.is_empty()).into_iter().chain(groups).collect::<Vec<_>>().join(",")
}

/// `DetailsSection`: a block without a heading, named for a screen reader.
fn named(label: &'static str) -> gpui_kit::Stateful<gpui_kit::Div> {
    div().id(label).role(Role::Region).aria_label(label).flex().flex_col()
}

/// How full the agent's context window is.
pub fn context(conversation: &Entity<Conversation>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let (used, size) = conversation.read(cx).shown.thread.usage.filter(|(_, size)| *size > 0)?;
    let percent = (used as f64 / size as f64 * 100.).clamp(0., 100.).round() as i64;
    let usage = UsageRow {
        icon: Some(icon("gauge", 16.).into_any_element()),
        label: "Context".into(),
        percent,
        value: format!("{percent}%"),
        title: format!("Context: {percent}% used"),
        details: vec![format!("{} of {} tokens", thousands(used), thousands(size))],
        tone: None,
    };
    Some(named("Context window").child(usage_rows("context", vec![usage], window, cx)).into_any_element())
}

/// Tokens a second over the whole turn, and the part of the input the cache had, in percent.
fn pace_of(pace: &Pace) -> (Option<String>, Option<String>) {
    let speed = (pace.seconds >= 1. && pace.output > 0).then(|| pace.output as f64 / pace.seconds);
    let speed = speed.map(|speed| if speed < 10. { format!("{speed:.1} tok/s") } else { format!("{speed:.0} tok/s") });
    let cache = (pace.read > 0).then(|| format!("{}%", (pace.cached.min(pace.read) as f64 / pace.read as f64 * 100.).round()));
    (speed, cache)
}

/// The speed of the last turn, and how much of its input the cache had.
pub fn pace(conversation: &Entity<Conversation>, cx: &mut App) -> Option<AnyElement> {
    let (speed, cache) = pace_of(&last_pace(&conversation.read(cx).shown.thread.rows)?);
    if speed.is_none() && cache.is_none() {
        return None;
    }
    let (muted, over) = (look(cx).text_muted, hover(cx));
    let line = |label: &'static str, value: String, title: &'static str, cx: &App| {
        let line =
            crate::look::page::text(div(), 500, 13., 18.).id(label).flex().h(px(32.)).items_center().justify_between().gap(px(12.)).rounded(radius::LG).px(px(10.)).hover(move |line| line.bg(over));
        tip(title, cx).on(line.child(div().font_weight(FontWeight::NORMAL).text_color(muted).child(label)).child(div().font_features(tabular()).child(value)))
    };
    let speed = speed.map(|speed| line("Average speed", speed, "Last turn: output tokens over the whole turn, with the time its tools took", cx));
    let cache = cache.map(|cache| line("Cache hits", cache, "Last turn: the part of the input read from the prompt cache", cx));
    Some(named("Speed and cache").children(speed).children(cache).into_any_element())
}

/// Every answer about the automations of this device starts with this key.
const AUTOMATIONS: &str = "automations/";

/// The scheduled tasks that write to the session, or to its project.
pub struct Automations {
    session: String,
    project: String,
    held: Held<View>,
    changing: bool,
    lists: Lists,
    _poll: Task<()>,
    _watched: Subscription,
}

enum Do {
    Run,
    Enable(bool),
}

/// When it runs, and what is with it now: "Every 2 hours · next in 5 min".
fn task_line(view: &TaskView, now: u64) -> String {
    let when = match &view.blocked {
        Some(blocked) => Some(blocked.clone()),
        None if !view.task.enabled => Some("paused".into()),
        None => view.next_run_at.map(|at| format!("next {}", relative_time(at, now))),
    };
    [Some(describe_trigger(&view.task.trigger)), when].into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// Whether the card of a session lists a task: one of the session, or one of its project that names no session.
fn concerns(task: &Automation, session: &str, project: &str) -> bool {
    task.thread.as_deref().filter(|thread| !thread.is_empty()).map_or_else(|| !task.project.is_empty() && task.project == project, |thread| thread == session)
}

impl Automations {
    pub fn new(session: &str, project: &str, lists: Lists, cx: &mut Context<Automations>) -> Automations {
        query::refresh_on("automations", AUTOMATIONS, cx);
        let held = query::query(format!("{AUTOMATIONS}view"), ade_host::automations::automations_view, cx).fresh_for(Duration::from_secs(10), cx);
        let watched = query::watch(&held, cx);
        let poll = poll(&held, Duration::from_secs(30), cx);
        Automations { session: session.into(), project: project.into(), held, changing: false, lists, _poll: poll, _watched: watched }
    }

    fn change(&mut self, task: String, act: Do, window: &mut Window, cx: &mut Context<Automations>) {
        self.changing = true;
        cx.notify();
        let title = if matches!(act, Do::Run) { "Could not run automation" } else { "Could not update automation" };
        let changed = host::call(
            move |app| async move {
                match act {
                    Do::Run => ade_host::automations::automation_task_run(app, task).await.map(|_| None),
                    Do::Enable(on) => ade_host::automations::automation_task_enable(app, task, on).await.map(Some),
                }
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let changed = changed.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = false;
                match changed {
                    Ok(next) => {
                        if let Some(next) = next {
                            query::set(&format!("{AUTOMATIONS}view"), next, cx);
                        }
                        query::invalidate(AUTOMATIONS, cx);
                    }
                    Err(error) => drop(toast_stack::show(Toast::error(title).description(error), window, cx)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn line(&self, view: &TaskView, now: u64, cx: &mut Context<Automations>) -> AnyElement {
        let (task, look) = (&view.task, look(cx));
        let running = view.active_runs > 0;
        let dot = match if running { TaskStatus::Running } else { task.last_status } {
            TaskStatus::Running => look.info,
            TaskStatus::Queued => look.warning,
            TaskStatus::Succeeded => look.success,
            TaskStatus::Failed => look.danger,
            TaskStatus::Never => fade(look.text_muted, 0.4),
        };
        let (muted, words) = (look.text_muted, fade(look.foreground, 0.8));
        let line = task_line(view, now);
        let mark = div()
            .relative()
            .flex()
            .flex_none()
            .size(px(16.))
            .text_color(muted)
            .child(icon("calendar-clock", 16.))
            .child(div().absolute().top(px(-4.)).right(px(-4.)).size(px(6.)).rounded_full().bg(dot));
        let (title, said, error) = (task.title.clone(), line.clone(), task.last_error.clone());
        let more = Tooltip::rich(move |_, cx| {
            let look = crate::look::look(cx);
            let error = error.clone().map(|error| div().text_color(look.danger).child(error));
            text(div(), 400, 12., 16.)
                .max_w(px(288.))
                .flex()
                .flex_col()
                .child(div().font_weight(FontWeight::MEDIUM).child(title.clone()))
                .child(div().text_color(look.text_muted).child(said.clone()))
                .children(error)
        });
        let names = div()
            .id("names")
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .child(text(div(), 500, 14., 20.).truncate().text_color(words).child(task.title.clone()))
            .child(small(div(), cx).font_weight(FontWeight::NORMAL).truncate().child(line));
        let names = more.side(gpui_kit::base::Placement::Left).max_w(px(320.)).on(names);
        let edit = icon_action("edit", format!("Edit {}", task.title), false, icon("pencil", 14.), cx).on_click(manage);
        let id = task.id.clone();
        let off = self.changing || view.blocked.is_some() || running;
        let run = (!matches!(task.trigger, Trigger::Webhook { .. })).then(|| {
            icon_action("run", format!("Run {} now", task.title), false, icon("play", 14.), cx)
                .disabled(off)
                .when(off, |button| button.opacity(0.5))
                .on_click(cx.listener(move |this, _, window, cx| this.change(id.clone(), Do::Run, window, cx)))
        });
        let (id, me) = (task.id.clone(), cx.weak_entity());
        let switch = Switch::new("enabled", task.enabled)
            .name(format!("{} {}", if task.enabled { "Pause" } else { "Resume" }, task.title))
            .disabled(self.changing)
            .on_change(move |on, window, cx| drop(me.update(cx, |this, cx| this.change(id.clone(), Do::Enable(on), window, cx))));
        div()
            .id(ElementId::Name(task.id.clone().into()))
            .role(Role::ListItem)
            .aria_label(task.title.clone())
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(radius::LG)
            .px(px(10.))
            .py(px(6.))
            .child(mark)
            .child(names)
            .child(edit)
            .children(run)
            .child(switch)
            .into_any_element()
    }
}

/// Opens where the scheduled tasks are managed.
fn manage(_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App) {
    nav::go(Go::Page(Page::Settings(Some("Scheduled tasks".into()))), window, cx);
}

impl Render for Automations {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Automations>) -> impl IntoElement {
        let Some(view) = self.held.data(cx).cloned() else { return div() };
        let now = times::now();
        let lines: Vec<_> = view.tasks.iter().filter(|view| concerns(&view.task, &self.session, &self.project)).map(|view| self.line(view, now, cx)).collect();
        if lines.is_empty() {
            return div();
        }
        let settings = icon_action("manage", "Manage scheduled tasks", false, icon("settings-2", 14.), cx).on_click(manage);
        let list = div().id("list").role(Role::List).flex().flex_col().children(lines);
        let list = self.lists.count(ScrollArea::plain("automations", ScrollbarAxis::Vertical).max_h(px(216.)).child(list));
        div().child(section("Automations", Some("Automations".into()), vec![settings.into_any_element()], cx).child(list))
    }
}

/// CPU, memory and disk of this machine, colored by whether work on it stalls.
fn load_rows(load: &MachineLoad, short: &[PressureKind]) -> Vec<UsageRow> {
    let tone = |kind| short.contains(&kind).then_some(Tone::Warning);
    let row =
        |label: &str, percent: i64, value: String, details, tone| UsageRow { icon: None, label: label.into(), percent, value, title: format!("{label}: {percent}% used"), details, tone: Some(tone) };
    let bytes = |bytes: u64| machine_bytes(bytes as f64);
    let percent = |space: Space| space_percent(shared::Space { used: space.used as f64, total: space.total as f64 });
    let space = |label: &str, space: Space, details, tone| row(label, percent(space), format!("{} / {}", bytes(space.used), bytes(space.total)), details, tone);
    let cpu = load.cpu.map(|cpu| {
        let percent = cpu.round() as i64;
        let cores = if tone(PressureKind::Cpu).is_some() { "Some tasks are waiting for a free CPU.".into() } else { format!("{} CPU{}", load.cores, if load.cores == 1 { "" } else { "s" }) };
        row("CPU", percent, format!("{percent}%"), vec![cores], tone(PressureKind::Cpu))
    });
    let memory = load.memory.map(|memory| {
        let waits = tone(PressureKind::Memory).is_some();
        let left = if waits { "Agents keep waiting while the system frees up memory.".into() } else { format!("{} available", bytes(memory.total.saturating_sub(memory.used))) };
        space("Memory", memory, vec![left], tone(PressureKind::Memory))
    });
    let disk = load.disk.map(|disk| {
        let low = tone(PressureKind::Disk).map(|_| "Running low on disk space.".to_string());
        let free = format!("{} free of {}", bytes(disk.total.saturating_sub(disk.used)), bytes(disk.total));
        space("Disk", disk, low.into_iter().chain([free]).collect(), tone(PressureKind::Disk))
    });
    [cpu, memory, disk].into_iter().flatten().collect()
}

pub struct Load {
    held: Held<MachineLoad>,
    pressure: Entity<Local>,
    _poll: Task<()>,
    _watched: [Subscription; 2],
}

impl Load {
    pub fn new(cx: &mut Context<Load>) -> Load {
        let held = query::query("thread-machine-load", |_| thread_machine_load(), cx).fresh_for(Duration::from_secs(5), cx);
        let pressure = pressure::local(cx);
        let watched = [query::watch(&held, cx), cx.observe(&pressure, |_, _, cx| cx.notify())];
        let poll = poll(&held, Duration::from_secs(5), cx);
        Load { held, pressure, _poll: poll, _watched: watched }
    }
}

impl Render for Load {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Load>) -> impl IntoElement {
        let Some(load) = self.held.data(cx).cloned() else { return div() };
        let short: Vec<_> = self.pressure.read(cx).pressure.iter().flat_map(|pressure| &pressure.notices).map(|notice| notice.kind).collect();
        let rows = load_rows(&load, &short);
        if rows.is_empty() {
            return div();
        }
        div().child(named("Machine load").child(usage_rows("machine-load", rows, window, cx)))
    }
}

fn open_usage() -> OpenUsage {
    Rc::new(|window, cx| nav::go(Go::Page(Page::Usage), window, cx))
}

/// The usage limits of the account the session runs on.
pub struct Limits {
    session: String,
    conversation: Entity<Conversation>,
    held: Held<SessionLimits>,
    /// The revision of the limits and whether the turn ran when they were asked for.
    asked: (u64, bool),
    quota: Option<(String, Entity<ThreadQuota>)>,
    _heard: [Subscription; 2],
}

impl Limits {
    pub fn new(conversation: Entity<Conversation>, cx: &mut Context<Limits>) -> Limits {
        let session = conversation.read(cx).id.clone();
        let of = session.clone();
        let held = query::blocking(format!("session-limits/{session}"), move |app| providers::session_limits(app, of.clone()), cx);
        let watched = query::watch(&held, cx);
        let state = |conversation: &Conversation| (conversation.shown.thread.limits_revision, conversation.working());
        let asked = state(conversation.read(cx));
        let heard = cx.observe(&conversation, move |this: &mut Limits, conversation, cx| {
            let now = state(conversation.read(cx));
            if now != std::mem::replace(&mut this.asked, now) {
                this.held.update(cx, |held, cx| held.refetch(cx));
            }
        });
        Limits { session, conversation, held, asked, quota: None, _heard: [watched, heard] }
    }
}

impl Render for Limits {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Limits>) -> impl IntoElement {
        let loaded = self.conversation.read(cx).loaded(cx);
        let Some(limits) = self.held.data(cx).cloned().filter(|_| loaded) else { return div() };
        if limits.chatgpt {
            return div().child(named("Usage limits").child(plan::plan(window, cx)));
        }
        let instance = if limits.account.is_empty() { limits.agent.to_lowercase() } else { limits.account.clone() };
        if self.quota.as_ref().is_none_or(|(of, _)| *of != instance) {
            let view = cx.new(|cx| ThreadQuota::new(instance.clone(), Some(open_usage()), cx));
            self.quota = Some((instance, view));
        }
        let quota = self.quota.as_ref().map(|(_, view)| view.clone());
        let windows: Vec<_> =
            limits.limits.iter().flat_map(|limits| &limits.windows).map(|limit| card_limit(&UsageLimitWindow { window: limit.window.clone(), used: limit.used, resets_at: limit.resets_at })).collect();
        let credits = limits.limits.as_ref().map(|limits| limits.credits.clone()).filter(|credits| windows.is_empty() && !credits.is_empty());
        let rows = (!windows.is_empty()).then(|| LimitRows { id: format!("limits of {}", self.session).into(), account: None, limits: windows, open_usage: Some(open_usage()) });
        let muted = look(cx).text_muted;
        let credits = credits.map(|credits| text(div(), 400, 12., 16.).flex().h(px(24.)).items_center().px(px(10.)).text_color(muted).child(credits));
        div().child(named("Usage limits").children(rows).children(credits).children(quota))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(content: &str, status: &str) -> PlanEntry {
        PlanEntry { content: content.into(), status: status.into() }
    }

    #[test]
    fn a_folded_list_of_tasks_shows_the_running_one_and_else_the_next() {
        let entries = [entry("a", "completed"), entry("b", "pending"), entry("c", "in_progress")];
        assert_eq!(current(&entries).unwrap().content, "c");
        assert_eq!(current(&entries[..2]).unwrap().content, "b");
        assert!(current(&entries[..1]).is_none());
    }

    #[test]
    fn numbers_are_grouped_by_three() {
        assert_eq!([0, 999, 1000, 123_456, 1_234_567].map(thousands), ["0", "999", "1,000", "123,456", "1,234,567"]);
    }

    #[test]
    fn the_speed_has_a_digit_more_below_ten_and_the_cache_never_passes_all() {
        let pace = |seconds, output, cached, read| pace_of(&Pace { seconds, output, cached, read });
        assert_eq!(pace(10., 95, 50, 200), (Some("9.5 tok/s".into()), Some("25%".into())));
        assert_eq!(pace(10., 1234, 300, 200), (Some("123 tok/s".into()), Some("100%".into())));
        assert_eq!(pace(0.5, 100, 0, 0), (None, None));
    }

    #[test]
    fn the_load_says_what_is_left_and_what_the_work_waits_for() {
        let gb = 1u64 << 30;
        let load = MachineLoad { cpu: Some(41.6), cores: 1, memory: Some(Space { used: 3 * gb, total: 8 * gb }), disk: Some(Space { used: 926 * gb, total: 1000 * gb }) };
        let rows = load_rows(&load, &[PressureKind::Disk]);
        let said: Vec<_> = rows.iter().map(|row| (row.value.as_str(), row.tone, row.details.join(" "))).collect();
        assert_eq!(said[0], ("42%", Some(None), "1 CPU".into()));
        assert_eq!(said[1], ("3.00 GB / 8.00 GB", Some(None), "5.00 GB available".into()));
        assert_eq!(said[2], ("926 GB / 1000 GB", Some(Some(Tone::Warning)), "Running low on disk space. 74.0 GB free of 1000 GB".into()));
        assert_eq!(rows[1].title, "Memory: 38% used");
    }
}
