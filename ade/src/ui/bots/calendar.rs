//! Calendar: the bots' scheduled work (`bots-calendar.tsx`), over the same tasks as Settings → Scheduled tasks. The page
//! changes the zone it shows the days in and the zone a task runs in, moves, skips, pauses and starts runs, and says
//! where and when they run: on this computer, while Agent is open.

use std::cell::Cell;
use std::future::Future;
use std::rc::Rc;
use std::sync::LazyLock;

use ade_core::bots::{Bot, BotState};
use ade_host::automations::model::{Run, TaskStatus, TaskView, Upcoming, View as Tasks};
use ade_host::automations::{
    automation_runs, automation_task_delete, automation_task_enable, automation_task_postpone, automation_task_run, automation_task_save, automation_task_skip, automations_upcoming, automations_view,
};
use ade_host::bots::View;
use ade_host::shell::AppHandle;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Window, div};
use jiff::tz::TimeZone;
use jiff::{ToSpan, civil};

use super::model::{day_in, time_in, week, zone};
use super::parts::*;
use super::prefs;
use super::state::Acts;
use crate::i18n::{tr, tr_with};
use crate::look::page::{px, text};
use crate::look::{look, radius};
use crate::query::{self, Held};
use crate::ui::automations::model::{TaskForm, TriggerKind, Unit, WEEK, describe_trigger, local_input, parse_local, relative_time, status_badge};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::date_field::{DateEvent, DateField, DateState, Kind};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::kit::tooltip;

/// Everything the host's schedules answer stands under this key.
const AUTOMATIONS: &str = "automations";

/// This computer's zone by its name.
pub fn here() -> &'static str {
    static HERE: LazyLock<String> = LazyLock::new(|| TimeZone::system().iana_name().unwrap_or("UTC").to_string());
    &HERE
}

/// Every zone to choose from, this computer's first.
pub fn zone_options(first: (&str, String)) -> Vec<(String, String)> {
    static ZONES: LazyLock<Vec<String>> = LazyLock::new(|| {
        let mut known: Vec<String> = jiff::tz::db().available().map(|name| name.to_string()).filter(|name| name.contains('/') && !name.starts_with("Etc/")).collect();
        known.sort();
        let mut zones = vec![here().to_string()];
        if here() != "UTC" {
            zones.push("UTC".into());
        }
        zones.extend(known.into_iter().filter(|name| name != here()));
        zones
    });
    std::iter::once((first.0.to_string(), first.1)).chain(ZONES.iter().map(|zone| (zone.clone(), zone.replace('_', " ")))).collect()
}

pub struct CalendarPage {
    ctx: Ctx,
    /// Only this bot's, in its own page.
    only: Option<String>,
    /// How many weeks from now the week starts.
    offset: i64,
    tasks: Held<Tasks>,
    runs: Held<Vec<Run>>,
    /// The runs ahead of the week that is shown, by its end and the schedules' revision.
    ahead: Option<((u64, u64), Held<Vec<Upcoming>>, Subscription)>,
    _changes: [Subscription; 3],
}

/// A run in the week, past or ahead.
struct Entry<'a> {
    key: String,
    at: u64,
    task: &'a TaskView,
    run: Option<&'a Run>,
}

impl CalendarPage {
    pub fn new(only: Option<String>, cx: &mut Context<CalendarPage>) -> CalendarPage {
        query::refresh_on("automations", AUTOMATIONS, cx);
        let tasks = query::query(format!("{AUTOMATIONS}/view"), automations_view, cx);
        let runs = query::query(format!("{AUTOMATIONS}/runs/all"), |app| automation_runs(app, None, false), cx);
        let _changes = [query::watch(&tasks, cx), query::watch(&runs, cx), crate::storage::observe(prefs::KEY, cx, |_, _, cx| cx.notify())];
        CalendarPage { ctx: Ctx::new(cx), only, offset: 0, tasks, runs, ahead: None, _changes }
    }

    fn follow(&mut self, days: &[civil::Date; 7], cx: &mut Context<Self>) {
        // Past the week in every zone.
        let until = days[6].checked_add(3.days()).ok().and_then(|day| day.to_zoned(TimeZone::UTC).ok()).map_or(0, |day| day.timestamp().as_millisecond() as u64);
        let key = (until, self.tasks.data(cx).map_or(0, |tasks| tasks.revision));
        if self.ahead.as_ref().is_some_and(|(known, ..)| *known == key) {
            return;
        }
        let ahead = query::query(format!("{AUTOMATIONS}/upcoming/{until}/{}", key.1), move |app| automations_upcoming(app, until), cx);
        let watched = query::watch(&ahead, cx);
        self.ahead = Some((key, ahead, watched));
    }

    fn week(&self, days: &[civil::Date; 7], mine: &[&TaskView], zone: &TimeZone, now: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let of = |id: &str| mine.iter().copied().find(|view| view.task.id == id);
        let (runs, ahead) = (self.runs.data(cx).cloned(), self.ahead.as_ref().and_then(|(_, ahead, _)| ahead.data(cx).cloned()));
        let mut entries: Vec<Entry> = Vec::new();
        for run in runs.iter().flat_map(|runs| runs.iter()) {
            if let Some(task) = of(&run.task) {
                entries.push(Entry { key: run.id.clone(), at: run.started_at.unwrap_or(run.created_at), task, run: Some(run) });
            }
        }
        for next in ahead.iter().flat_map(|ahead| ahead.iter()) {
            if let Some(task) = of(&next.task) {
                entries.push(Entry { key: format!("{}:{}", next.task, next.at), at: next.at, task, run: None });
            }
        }
        entries.sort_by_key(|entry| entry.at);
        let (tag, today) = (tag(cx), day_in(now, zone));
        let (border, accent, muted, secondary) = (look(cx).border, look(cx).accent, look(cx).surface_muted, look(cx).text_secondary);
        let days = days.iter().map(|day| {
            let here: Vec<&Entry> = entries.iter().filter(|entry| day_in(entry.at, zone) == *day).collect();
            let more = here.len().saturating_sub(12);
            let shown: Vec<AnyElement> = here
                .into_iter()
                .take(12)
                .map(|entry| {
                    let past = entry.run.map(|run| status_badge(run.status).0);
                    let title = &entry.task.task.title;
                    let tip = format!("{title}: {}", past.map_or_else(|| describe_trigger(&entry.task.task.trigger), str::to_string));
                    let (session, task) = (entry.run.and_then(|run| run.session.clone()), entry.task.clone());
                    let event = pressable(SharedString::from(entry.key.clone()), format!("{} {title}", time_in(entry.at, zone, &tag)), px(5.), window, cx)
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .px(px(6.))
                        .py(px(3.))
                        .rounded(px(5.))
                        .when(past.is_none(), |event| event.bg(muted))
                        .on_click(cx.listener(move |page, _, window, cx| match &session {
                            Some(session) => open_session(session, window, cx),
                            None => page.edit(Some(task.clone()), window, cx),
                        }))
                        .child(div().font_features(crate::ui::kit::tabular()).text_color(secondary).child(time_in(entry.at, zone, &tag)))
                        .child(div().truncate().child(SharedString::from(title.clone())))
                        .children(past.map(|past| quiet(past, cx)));
                    tooltip::tip(text(event, 400, 12., 16.), tip.into()).into_any_element()
                })
                .collect();
            div()
                .flex()
                .flex_col()
                .flex_1()
                .flex_basis(px(110.))
                .min_w(px(110.))
                .min_h(px(96.))
                .gap(px(4.))
                .p(px(6.))
                .rounded(radius::LG)
                .border_1()
                .border_color(if *day == today { accent } else { border })
                .child(text(div(), 400, 12., 20.).text_color(secondary).child(day_name(*day, cx)))
                .children(shown)
                .when(more > 0, |day| day.child(quiet(format!("and {more} more"), cx)))
                .into_any_element()
        });
        let days: Vec<AnyElement> = days.collect();
        div().id("bots-week").role(Role::List).aria_label("Week").flex().flex_none().flex_wrap().gap(px(6.)).children(days).into_any_element()
    }

    fn body(&mut self, view: &Rc<View>, now: u64, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let name = prefs::get(cx).zone;
        let zone = zone(&name);
        let days = week(now, &zone, self.offset);
        self.follow(&days, cx);
        let tasks = self.tasks.data(cx).cloned();
        let mine: Vec<&TaskView> = tasks.iter().flat_map(|tasks| tasks.tasks.iter()).filter(|view| !view.task.bot.is_empty() && self.only.as_ref().is_none_or(|only| view.task.bot == *only)).collect();
        let step = |by: i64| {
            cx.listener(move |page: &mut CalendarPage, _, _, cx| {
                page.offset += by;
                cx.notify();
            })
        };
        let mut parts = vec![
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_end()
                .gap(px(8.))
                .child(button("week-before", "Previous", Variant::Ghost).disabled(self.offset == 0).on_click(step(-1)))
                .child(button("week-after", "Next week", Variant::Ghost).on_click(step(1)))
                .child(spacer())
                .child(
                    Choice::new("calendar-zone", "Show times in", name.clone())
                        .options(zone_options(("", format!("This computer's ({})", here()))))
                        .on_change(|zone, _, cx| prefs::change(|prefs| prefs.zone = zone, cx)),
                )
                .child(button("new-routine", "New routine", Variant::Primary).disabled(view.bots.is_empty()).on_click(cx.listener(|page, _, window, cx| page.edit(None, window, cx))))
                .into_any_element(),
            self.week(&days, &mine, &zone, now, window, cx),
        ];
        let ahead_error = self.ahead.as_ref().and_then(|(_, ahead, _)| ahead.error(cx).cloned());
        if let Some(error) = ahead_error.or_else(|| self.runs.error(cx).cloned()) {
            parts.push(div().id("week-failed").role(Role::Alert).child(SharedString::from(format!("The week could not be read. {error}"))).into_any_element());
        }
        parts.push(subhead("Routines").into_any_element());
        if let Some(error) = self.tasks.error(cx).cloned() {
            parts.push(div().id("tasks-failed").role(Role::Alert).child(SharedString::from(format!("The schedules could not be read. {error}"))).into_any_element());
        }
        if tasks.is_some() && mine.is_empty() {
            parts.push(empty(if self.only.is_some() { "This bot has no routines." } else { "No bot has a routine yet." }, cx).into_any_element());
        }
        let cards: Vec<AnyElement> = mine.iter().map(|task| self.routine(task, view, &zone, now, window, cx)).collect();
        parts.push(stacked().children(cards).into_any_element());
        parts
    }

    fn routine(&self, of: &TaskView, view: &View, zone: &TimeZone, now: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let task = &of.task;
        let id = |name: &str| SharedString::from(format!("{name}:{}", task.id));
        let bot = view.bots.iter().find(|bot| bot.id == task.bot);
        let (busy, due) = (self.ctx.busy(cx), task.enabled && of.next_run_at.is_some());
        let failed = (task.last_status == TaskStatus::Failed).then(|| {
            let badge = Badge::new(id("failed"), "Last run failed").small().tone(Tone::Danger);
            match &task.last_error {
                Some(error) => tooltip::tip(div().id(id("why")).child(badge), error.clone().into()).into_any_element(),
                None => badge.into_any_element(),
            }
        });
        let switched = task.id.clone();
        let enables = cx.processor(move |page: &mut CalendarPage, on: bool, _, cx| {
            let task = switched.clone();
            page.act(if on { "Resumed." } else { "Paused." }, move |app| automation_task_enable(app, task, on), |_| (), cx);
        });
        let zoned = if task.time_zone.is_empty() { format!("this computer's time ({})", here()) } else { task.time_zone.clone() };
        let next = if !task.enabled {
            "Paused".to_string()
        } else if let Some(blocked) = &of.blocked {
            blocked.clone()
        } else {
            of.next_run_at.map_or("No next run".into(), |next| format!("Next {}: {} {}", relative_time(next, now), day_in(next, zone), time_in(next, zone, &tag(cx))))
        };
        let missed = if task.skip_missed { "A run more than 10 minutes late is left out." } else { "A missed time runs once when Agent opens." };
        let mut said = format!("{next}. {missed}");
        if view.read_only {
            said += " Bots are read-only, so runs wait.";
        }
        if let Some(bot) = bot.filter(|bot| bot.state == BotState::Paused) {
            said += &format!(" {} is paused, so runs wait.", bot.name);
        }
        let (starts, skips, moved, edited) = (task.id.clone(), task.id.clone(), of.clone(), of.clone());
        card(id("routine"), task.title.clone(), cx)
            .child(
                line()
                    .child(bot_name(id("bot"), bot, true, window, cx))
                    .when(task.postponed.is_some(), |line| line.child(Badge::new(id("moved"), "Moved once").small().tone(Tone::Info)))
                    .when(of.active_runs > 0, |line| line.child(Badge::new(id("running"), "Running").small().tone(Tone::Info)))
                    .children(failed)
                    .child(spacer())
                    .child(Switch::new(id("on"), task.enabled).name(format!("{} on", task.title)).on_change(enables)),
            )
            .child(heading(task.title.clone()))
            .child(div().child(SharedString::from(format!("{}, {zoned}", describe_trigger(&task.trigger)))))
            .child(quiet(said, cx))
            .child(
                line()
                    .child(button(id("run"), "Run now", Variant::Secondary).disabled(busy).on_click(cx.listener(move |page, _, _, cx| {
                        let task = starts.clone();
                        page.act("Started.", move |app| automation_task_run(app, task), |_| (), cx);
                    })))
                    .child(button(id("postpone"), "Postpone…", Variant::Ghost).disabled(busy || !due).on_click(cx.listener(move |page, _, window, cx| page.postpone(&moved, window, cx))))
                    .child(button(id("skip"), "Skip next", Variant::Ghost).disabled(busy || !due).on_click(cx.listener(move |page, _, _, cx| {
                        let task = skips.clone();
                        page.act("The next run is left out.", move |app| automation_task_skip(app, task), |_| (), cx);
                    })))
                    .child(button(id("edit"), "Edit…", Variant::Ghost).on_click(cx.listener(move |page, _, window, cx| page.edit(Some(edited.clone()), window, cx)))),
            )
            .into_any_element()
    }

    /// Changes a schedule, reads the schedules again whatever came of it, and calls `then` when it is done.
    fn act<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(
        &self,
        note: &'static str,
        work: impl FnOnce(AppHandle) -> F + Send + 'static,
        then: impl FnOnce(&mut App) + 'static,
        cx: &mut App,
    ) {
        act(&self.ctx.acts, note, work, then, cx);
    }

    fn edit(&mut self, task: Option<TaskView>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.ctx.view(cx) else { return };
        let form = match &task {
            Some(of) => match TaskForm::of(&of.task, of.has_secret) {
                Some(form) => form,
                None => return,
            },
            None => TaskForm { bot: self.only.clone().unwrap_or_default(), time_zone: here().into(), ..TaskForm::empty("", Vec::new()) },
        };
        let acts = self.ctx.acts.clone();
        let form = cx.new(|cx| RoutineForm::new(form, view, task, acts, window, cx));
        let title = form.read(cx).task.as_ref().map_or("New routine".to_string(), |of| format!("Edit {}", of.task.title));
        let shown = form.clone();
        let handle = Dialog::new(move |handle, window, _| {
            ScrollArea::plain("routine-scroll", ScrollbarAxis::Vertical)
                .max_h(window.viewport_size().height - px(48.))
                .child(Header::new(handle).title(title.clone()).description("Each run is a job of the bot, with its access and its limits."))
                .child(body().child(shown.clone()))
        })
        .w(px(576.))
        .open(window, cx);
        form.update(cx, |form, _| form.dialog = Some(handle));
    }

    fn postpone(&mut self, of: &TaskView, window: &mut Window, cx: &mut Context<Self>) {
        let from = of.next_run_at.unwrap_or_else(now) + 3_600_000;
        let (id, title, acts) = (of.task.id.clone(), of.task.title.clone(), self.ctx.acts.clone());
        let form = cx.new(|cx| Postpone::new(id, from, acts, window, cx));
        let shown = form.clone();
        let handle = Dialog::new(move |handle, _, cx| {
            div().child(Header::new(handle).title(tr_with("Postpone {title}", &[("title", &title)], cx)).description(tr("Only the next run moves.", cx))).child(body().child(shown.clone()))
        })
        .w(px(416.))
        .open(window, cx);
        form.update(cx, |form, _| form.dialog = Some(handle));
    }
}

fn act<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(
    acts: &Entity<Acts>,
    note: &'static str,
    work: impl FnOnce(AppHandle) -> F + Send + 'static,
    then: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    let asked = crate::host::call(work, cx);
    let work = cx.spawn(async move |cx| {
        let answer = asked.await;
        cx.update(|cx| query::invalidate(AUTOMATIONS, cx));
        answer.map(|_| ())
    });
    acts.update(cx, |acts, cx| acts.track("run", note, work, cx, move |(), cx| then(cx)));
}

/// `Mon, 20 Dec`, as the interface's language has it.
fn day_name(day: civil::Date, cx: &App) -> String {
    day.at(12, 0, 0, 0).to_zoned(TimeZone::UTC).map(|at| crate::i18n::date(&at, "EEEMMMd", cx)).unwrap_or_default()
}

/// The language the interface writes its times in.
pub fn tag(cx: &App) -> String {
    cx.try_global::<crate::i18n::Language>().map_or("en".to_string(), |language| language.formats.clone())
}

/// Asks before a routine is deleted.
fn delete(of: &TaskView, acts: Entity<Acts>, window: &mut Window, cx: &mut App) {
    let (id, title) = (of.task.id.clone(), of.task.title.clone());
    let sent = Rc::new(Cell::new(false));
    Dialog::new(move |handle, _, cx| {
        let (id, acts, handle_in, sent) = (id.clone(), acts.clone(), handle.clone(), sent.clone());
        let failed = acts.read(cx).error.clone();
        let busy = acts.read(cx).is_busy();
        let cancels = handle.clone();
        let danger = look(cx).danger;
        div().child(Header::new(handle).title(format!("Delete {title}?")).description("It stops running. The sessions it started stay.")).child(
            body()
                .flex()
                .flex_col()
                .gap(px(12.))
                .when(sent.get() && !failed.is_empty(), |body| body.child(div().id("delete-failed").role(Role::Alert).text_color(danger).child(failed.clone())))
                .child(div().flex().justify_end().gap(px(8.)).child(Button::new("keep").variant(Variant::Ghost).label("Cancel").on_click(move |_, window, cx| cancels.close(window, cx))).child(
                    Button::new("delete-routine").variant(Variant::Danger).label("Delete routine").loading(busy).on_click(move |_, window, cx| {
                        let (task, handle, window) = (id.clone(), handle_in.clone(), window.window_handle());
                        sent.set(true);
                        let closes = move |cx: &mut App| {
                            let _ = window.update(cx, |_, window, cx| handle.close(window, cx));
                        };
                        act(&acts, "Deleted.", move |app| automation_task_delete(app, task), closes, cx);
                    }),
                )),
        )
    })
    .alert()
    .w(px(416.))
    .open(window, cx);
}

impl Render for CalendarPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.ctx.view(cx) else { return div().into_any_element() };
        let parts = self.body(&view, now(), window, cx);
        if self.only.is_some() {
            return div().flex().flex_col().flex_none().gap(px(12.)).children(notices(&self.ctx.acts, cx)).children(parts).into_any_element();
        }
        let note = "Runs on this computer while Agent is open. A closed or sleeping computer misses its times; each routine says what happens then.";
        page("bots-calendar", "Calendar")
            .child(page_head("Calendar", note, cx))
            .children(notices(&self.ctx.acts, cx))
            .child(scroll("bots-calendar-scroll").child(column().children(parts)))
            .into_any_element()
    }
}

// ---- The dialogs ----------------------------------------------------------------------------------------------------

/// What a routine is and when it runs.
struct RoutineForm {
    form: TaskForm,
    view: Rc<View>,
    task: Option<TaskView>,
    acts: Entity<Acts>,
    title: Entity<InputState>,
    prompt: Entity<TextareaState>,
    time: Entity<DateState>,
    every: Entity<InputState>,
    cron: Entity<InputState>,
    run_at: Entity<DateState>,
    problem: SharedString,
    dialog: Option<Handle>,
    _changes: Vec<Subscription>,
}

impl RoutineForm {
    fn new(form: TaskForm, view: Rc<View>, task: Option<TaskView>, acts: Entity<Acts>, window: &mut Window, cx: &mut Context<RoutineForm>) -> RoutineForm {
        acts.update(cx, |acts, cx| acts.dismiss(cx));
        let title = field(form.title.clone(), window, cx);
        let (every, cron) = (field(form.every.clone(), window, cx), field(form.cron.clone(), window, cx));
        let (time, run_at) = (cx.new(|cx| DateState::new(Kind::Time, &form.time, cx)), cx.new(|cx| DateState::new(Kind::DateTime, &form.run_at, cx)));
        let mut _changes = vec![cx.observe(&acts, |_, _, cx| cx.notify())];
        for date in [&time, &run_at] {
            _changes.push(cx.subscribe_in(date, window, |form, _, event, window, cx| {
                if matches!(event, DateEvent::Enter) {
                    form.save(window, cx);
                }
            }));
        }
        for field in [&title, &every, &cron] {
            _changes.push(cx.subscribe_in(field, window, |form, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    form.save(window, cx);
                }
            }));
        }
        RoutineForm { prompt: area(form.prompt.clone(), 5, window, cx), title, time, every, cron, run_at, form, view, task, acts, problem: SharedString::default(), dialog: None, _changes }
    }

    fn set(&mut self, change: impl FnOnce(&mut TaskForm), cx: &mut Context<Self>) {
        change(&mut self.form);
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut form = TaskForm {
            title: self.title.read(cx).value().to_string(),
            prompt: self.prompt.read(cx).value().to_string(),
            time: self.time.read(cx).value(),
            every: self.every.read(cx).value().to_string(),
            cron: self.cron.read(cx).value().to_string(),
            run_at: self.run_at.read(cx).value(),
            ..self.form.clone()
        };
        self.problem = if form.bot.is_empty() { "Choose a bot.".into() } else { form.problem(now()).map(|problem| problem.message).unwrap_or_default().into() };
        cx.notify();
        if !self.problem.is_empty() || self.acts.read(cx).is_busy() {
            return;
        }
        if form.project.is_empty() {
            form.project = self.view.bots.iter().find(|bot: &&Bot| bot.id == form.bot).map(|bot| bot.project.clone()).unwrap_or_default();
        }
        let (dialog, window) = (self.dialog.clone(), window.window_handle());
        let closes = move |cx: &mut App| {
            let _ = window.update(cx, |_, window, cx| dialog.inspect(|dialog| dialog.close(window, cx)));
        };
        act(&self.acts, "Saved.", move |app| automation_task_save(app, form.draft()), closes, cx);
    }

    fn times(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let this = cx.weak_entity();
        let sets = move |change: fn(&mut TaskForm, &str)| {
            let this = this.clone();
            move |value: String, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |form, cx| form.set(|form| change(form, &value), cx));
            }
        };
        let kinds = [("fixed_time", "At a time"), ("interval", "Every"), ("cron", "Cron"), ("once", "Once")];
        let kind = match self.form.kind {
            TriggerKind::Interval => "interval",
            TriggerKind::Cron => "cron",
            TriggerKind::Once => "once",
            _ => "fixed_time",
        };
        let mut fields = vec![
            Choice::new("routine-kind", "When", kind)
                .options(kinds)
                .on_change(sets(|form, kind| {
                    form.kind = match kind {
                        "interval" => TriggerKind::Interval,
                        "cron" => TriggerKind::Cron,
                        "once" => TriggerKind::Once,
                        _ => TriggerKind::FixedTime,
                    }
                }))
                .into_any_element(),
        ];
        match self.form.kind {
            TriggerKind::FixedTime => {
                fields.push(DateField::new(&self.time, "Time").muted(look(cx).text_secondary).labelled().into_any_element());
                let days = WEEK.map(|(day, label)| {
                    let on = self.form.weekdays.contains(&day);
                    button(label, label, if on { Variant::Primary } else { Variant::Secondary }).on_click(cx.listener(move |form, _, _, cx| {
                        form.set(|form| if on { form.weekdays.retain(|one| *one != day) } else { form.weekdays.push(day) }, cx);
                    }))
                });
                fields.push(div().id("routine-days").role(Role::Group).aria_label("Days, none for every day").flex().flex_wrap().gap(px(4.)).children(days).into_any_element());
            }
            TriggerKind::Interval => {
                let units = Unit::ALL.map(|unit| (unit.label(), unit.label()));
                let unit = Choice::new("routine-unit", "Unit", self.form.unit.label()).options(units).on_change(sets(|form, label| {
                    form.unit = Unit::ALL.into_iter().find(|unit| unit.label() == label).unwrap_or(form.unit);
                }));
                fields.push(div().flex().items_end().gap(px(8.)).child(Input::new(&self.every, "Every").muted(look(cx).text_secondary).labelled()).child(unit).into_any_element());
            }
            TriggerKind::Cron => fields.push(Input::new(&self.cron, "Cron").muted(look(cx).text_secondary).labelled().into_any_element()),
            _ => fields.push(DateField::new(&self.run_at, format!("Day and time, on this computer ({})", here())).muted(look(cx).text_secondary).labelled().into_any_element()),
        }
        if matches!(self.form.kind, TriggerKind::FixedTime | TriggerKind::Cron) {
            let zones = zone_options(("", format!("This computer's, wherever it is ({})", here())));
            fields.push(Choice::new("routine-zone", "Time zone", self.form.time_zone.clone()).options(zones).on_change(sets(|form, zone| form.time_zone = zone.into())).into_any_element());
        }
        let missed = Choice::new("routine-missed", "When Agent was closed at that time", if self.form.skip_missed { "skip" } else { "late" })
            .options([("late", "Run once when it opens"), ("skip", "Leave the run out")])
            .on_change(sets(|form, missed| form.skip_missed = missed == "skip"));
        fields.push(missed.into_any_element());
        fields
    }
}

impl Render for RoutineForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let (busy, failed) = (self.acts.read(cx).is_busy(), self.acts.read(cx).error.clone());
        let problem = if self.problem.is_empty() { failed } else { self.problem.clone() };
        let when =
            if self.form.kind == TriggerKind::Webhook { vec![quiet("Runs when a request arrives. Its address is in Settings → Scheduled tasks.", cx).into_any_element()] } else { self.times(cx) };
        let danger = look(cx).danger;
        let (saved, acts) = (self.task.clone(), self.acts.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(Choice::new("routine-bot", "Bot", self.form.bot.clone()).options(bot_options(&self.view, ("", "Choose a bot"))).on_change(move |bot, _, cx| {
                let _ = this.update(cx, |form, cx| form.set(|form| form.bot = bot, cx));
            }))
            .child(Input::new(&self.title, "Name").muted(look(cx).text_secondary).labelled())
            .child(Textarea::new(&self.prompt, "What to do").muted(look(cx).text_secondary).labelled())
            .children(when)
            .when(!problem.is_empty(), |form| form.child(div().id("routine-problem").role(Role::Alert).text_color(danger).child(problem)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .when_some(saved, |line, of| {
                        line.child(Button::new("routine-delete").variant(Variant::Ghost).label("Delete…").on_click(cx.listener(move |form, _, window, cx| {
                            if let Some(dialog) = &form.dialog {
                                dialog.close(window, cx);
                            }
                            delete(&of, acts.clone(), window, cx);
                        })))
                    })
                    .child(spacer())
                    .child(Button::new("routine-cancel").variant(Variant::Ghost).label("Cancel").on_click(cx.listener(|form, _, window, cx| {
                        if let Some(dialog) = &form.dialog {
                            dialog.close(window, cx);
                        }
                    })))
                    .child(Button::new("routine-save").variant(Variant::Primary).label("Save").loading(busy).on_click(cx.listener(|form, _, window, cx| form.save(window, cx)))),
            )
    }
}

/// Moves the next run of a task once; its schedule stays (`PostponeDialog`).
struct Postpone {
    task: String,
    at: Entity<DateState>,
    acts: Entity<Acts>,
    dialog: Option<Handle>,
    _changes: [Subscription; 2],
}

impl Postpone {
    fn new(task: String, from: u64, acts: Entity<Acts>, window: &mut Window, cx: &mut Context<Postpone>) -> Postpone {
        acts.update(cx, |acts, cx| acts.dismiss(cx));
        let at = cx.new(|cx| DateState::new(Kind::DateTime, &local_input(from), cx));
        let enters = cx.subscribe_in(&at, window, |form, _, event, window, cx| match event {
            DateEvent::Change => cx.notify(),
            DateEvent::Enter => form.save(window, cx),
        });
        Postpone { task, at, _changes: [cx.observe(&acts, |_, _, cx| cx.notify()), enters], acts, dialog: None }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = parse_local(&self.at.read(cx).value()) else { return };
        let (task, dialog, window) = (self.task.clone(), self.dialog.clone(), window.window_handle());
        let closes = move |cx: &mut App| {
            let _ = window.update(cx, |_, window, cx| dialog.inspect(|dialog| dialog.close(window, cx)));
        };
        act(&self.acts, "Moved once. Later runs keep their times.", move |app| automation_task_postpone(app, task, at), closes, cx);
    }
}

impl Render for Postpone {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let known = parse_local(&self.at.read(cx).value()).is_some();
        let failed = Some(self.acts.read(cx).error.clone()).filter(|error| !error.is_empty());
        let error = if known { failed } else { Some(tr("Pick the day and time.", cx)) };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(DateField::new(&self.at, tr_with("New time, on this computer ({zone})", &[("zone", &here())], cx)).muted(look(cx).text_secondary).labelled().error(error))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(Button::new("postpone-cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(cx.listener(|form, _, window, cx| {
                        if let Some(dialog) = &form.dialog {
                            dialog.close(window, cx);
                        }
                    })))
                    .child(Button::new("postpone-save").variant(Variant::Primary).label(tr("Postpone", cx)).disabled(!known).on_click(cx.listener(|form, _, window, cx| form.save(window, cx)))),
            )
    }
}
