//! The "Update everything" window (`update-everything-dialog.tsx`): it asks every part and computer first, shows what
//! would change and what is left out, and changes nothing before Update is chosen. Then each row shows how its update
//! goes, a failed one can be tried again, and this app restarts last after a countdown that Later stops. Hidden while it
//! runs, it comes back when `ssh` asks something, which only this window can answer, and when the run ends.

use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_host::environments::{self as computers, Action, HostView};
use ade_host::providers::maintenance::provider_maintenance;
use ade_host::updates::cli::CliStatus;
use ade_host::updates::{self as app_updates, CliUpdate, Status, UpdateState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AsyncApp, Bounds, Context, Div, Entity, Global, HighlightStyle, Hsla, PathBuilder, Pixels, Role, SharedString, StyledText, Subscription, Task, Window, canvas,
    div, point, px,
};
use serde_json::{Value, json};

use super::everything::{self, APP_ITEM, Findings, Item, Kind, Plan, Progress, Progresses, Said, effects, is_asked, is_out_of_reach, plan, tally};
use super::{RESTART_DELAY, Updates, updates};
use crate::i18n::{tr, tr_with};
use crate::look::look;
use crate::ui::drafts;
use crate::ui::environments::model::OpenPrompt;
use crate::ui::environments::parts::{footer, note, problem, sm, wide, words, xs};
use crate::ui::environments::{Answered, Follow, OfflineCommand, PromptForm, data as environments};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::focus_visible;
use crate::ui::kit::markdown::prose;
use crate::ui::providers::{self, maintenance::Release};
use crate::{host, query};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Checking,
    Ready,
    Running,
    Ended,
}

/// A question of `ssh` on the way to a computer.
#[derive(Clone, Debug, PartialEq)]
struct Asked {
    job: String,
    host: SharedString,
    prompt: OpenPrompt,
}

pub struct UpdateEverything {
    window: AnyWindowHandle,
    dialog: Option<Handle>,
    phase: Phase,
    plan: Plan,
    progress: Progresses,
    asked: Vec<Asked>,
    /// The first question's form.
    form: Option<(Entity<PromptForm>, Subscription)>,
    /// The seconds until the restart.
    countdown: Option<u32>,
    counting: Option<Task<()>>,
    failure: SharedString,
    jobs: HashSet<String>,
    /// Each check has a number: one that was closed answers into nothing.
    round: usize,
    skipped: bool,
}

struct Shared(Entity<UpdateEverything>);

impl Global for Shared {}

/// The main window has the dialog from now on.
pub fn install(window: &Window, cx: &mut App) {
    let window = window.window_handle();
    let view = cx.new(|_| UpdateEverything::new(window));
    cx.set_global(Shared(view));
}

/// Opens it from anywhere in the app, and looks for updates unless a run goes on.
pub fn open_update_everything(cx: &mut App) {
    let Some(Shared(view)) = cx.try_global::<Shared>() else { return };
    view.clone().update(cx, |view, cx| {
        view.later(cx, |view, window, cx| {
            view.show(window, cx);
            if view.round == 0 || matches!(view.phase, Phase::Ended | Phase::Ready) {
                view.check(cx);
            }
        });
    });
}

/// The window with this plan and how far it is, for its tests and the comparison with the web.
pub fn sample(plan: Plan, phase: Phase, progress: Progresses, window: &mut Window, cx: &mut App) -> Entity<UpdateEverything> {
    install(window, cx);
    let view = cx.global::<Shared>().0.clone();
    view.update(cx, |view, cx| {
        (view.plan, view.phase, view.progress) = (plan, phase, progress);
        view.show(window, cx);
    });
    view
}

/// Begins an update and follows its state until it has ended. An event from before the start, such as the end of an
/// earlier run, is not this run's.
async fn follow<T: Clone + 'static>(
    begin: impl FnOnce(&mut App) -> Task<Result<T, String>>,
    read: fn(&Updates) -> Option<&T>,
    revision: fn(&T) -> u64,
    ended: fn(&T) -> bool,
    heard: impl Fn(&T, &mut App),
    cx: &mut AsyncApp,
) -> Result<T, String> {
    let (tells, told) = async_channel::unbounded();
    let updates = cx.update(updates);
    let _watch = cx.update(|cx| {
        cx.observe(&updates, move |_, _| {
            let _ = tells.try_send(());
        })
    });
    let first = cx.update(begin).await?;
    let started = revision(&first).max(1);
    let mut state = first;
    loop {
        cx.update(|cx| heard(&state, cx));
        if revision(&state) >= started && ended(&state) {
            return Ok(state);
        }
        if told.recv().await.is_err() {
            return Ok(state);
        }
        if let Some(newer) = updates.read_with(cx, |updates, _| read(updates).filter(|newer| revision(newer) >= revision(&state)).cloned()) {
            state = newer;
        }
    }
}

async fn maintenance<T: serde::de::DeserializeOwned>(request: Value, cx: &mut AsyncApp) -> Result<T, String> {
    let answer = cx.update(|cx| host::call(move |app| provider_maintenance(app, request), cx)).await?;
    serde_json::from_value(answer).map_err(|error| error.to_string())
}

async fn provider_releases(cx: &mut AsyncApp) -> Result<Vec<Release>, String> {
    let options: Value = maintenance(json!({ "action": "read" }), cx).await?;
    let refused = match (&options["locked"], &options["checks"]) {
        (Value::Bool(true), _) => "Managed by policy.",
        (_, Value::Bool(true)) => return maintenance(json!({ "action": "check" }), cx).await,
        _ => "Provider update checks are off.",
    };
    Err(cx.update(|cx| tr(refused, cx)).to_string())
}

impl UpdateEverything {
    fn new(window: AnyWindowHandle) -> UpdateEverything {
        UpdateEverything {
            window,
            dialog: None,
            phase: Phase::default(),
            plan: Plan::default(),
            progress: Progresses::default(),
            asked: Vec::new(),
            form: None,
            countdown: None,
            counting: None,
            failure: SharedString::default(),
            jobs: HashSet::new(),
            round: 0,
            skipped: false,
        }
    }

    /// Runs `act` with the window, after what runs now.
    fn later(&self, cx: &mut Context<Self>, act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        let (this, window) = (cx.entity(), self.window);
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| this.update(cx, |this, cx| act(this, window, cx)));
        });
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.as_ref().is_some_and(|dialog| dialog.is_open(cx)) {
            return cx.notify();
        }
        let (shown, asked, closed) = (cx.entity(), cx.entity(), cx.entity());
        let name = self.title(cx);
        self.dialog = Some(
            wide(Dialog::of(&shown, |view, dialog, window, cx| view.content(dialog, window, cx)), 40., window)
                .name(name)
                // Once the restart began it is not stopped by closing the window, and a question has to be answered or
                // declined.
                .on_ask(move |_, _, cx| asked.read(cx).may_close())
                .on_close(move |_, cx| closed.update(cx, |view, cx| view.closed(cx)))
                .open(window, cx),
        );
    }

    fn may_close(&self) -> bool {
        self.countdown != Some(0) && !(self.phase == Phase::Running && !self.asked.is_empty())
    }

    fn closed(&mut self, cx: &mut Context<Self>) {
        (self.countdown, self.counting) = (None, None);
        if self.phase == Phase::Checking {
            self.round += 1;
            self.phase = Phase::Ready;
            for job in self.jobs.clone() {
                cancel(job, cx);
            }
        }
        cx.notify();
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        self.round += 1;
        let mine = self.round;
        (self.phase, self.plan, self.progress, self.failure) = (Phase::Checking, Plan::default(), Progresses::default(), SharedString::default());
        cx.notify();
        let app = super::check(cx);
        let cli = host::call(|app| async move { app_updates::update_cli_check(app.state()).await }, cx);
        let providers = cx.spawn(async move |_, cx| provider_releases(cx).await);
        let hosts = cx.spawn(async move |this, cx| {
            let this = this.upgrade().ok_or("Closed.")?;
            find_hosts(this, mine, cx).await
        });
        cx.spawn(async move |this, cx| {
            let (app, cli, providers, found) = (app.await, cli.await, providers.await, hosts.await);
            let (hosts, notices) = found.unwrap_or_else(|error: String| (Vec::new(), vec![error]));
            let _ = this.update(cx, |this, cx| {
                if let Ok(rows) = &providers {
                    // Kept, so the pill in the sidebar knows it too.
                    providers::maintenance::heard(rows.clone(), false, cx);
                }
                if this.round != mine {
                    return;
                }
                this.plan = plan(Findings { app, cli, providers, hosts, notices }, &|source| tr(source, cx));
                this.phase = Phase::Ready;
                cx.notify();
            });
        })
        .detach();
    }

    /// The questions of `job` now, in place of the ones it had.
    fn questions(&mut self, job: &str, host: &SharedString, prompts: &[OpenPrompt], cx: &mut Context<Self>) {
        let mut asked: Vec<Asked> = self.asked.iter().filter(|asked| asked.job != job).cloned().collect();
        asked.extend(prompts.iter().map(|prompt| Asked { job: job.into(), host: host.clone(), prompt: prompt.clone() }));
        if asked == self.asked {
            return;
        }
        self.asked = asked;
        self.later(cx, |this, window, cx| {
            let first = this.asked.first().cloned();
            if this.form.as_ref().map(|(form, _)| &form.read(cx).prompt) != first.as_ref().map(|asked| &asked.prompt) {
                this.form = first.map(|asked| {
                    let form = cx.new(|cx| PromptForm::new(asked.job, asked.prompt, window, cx));
                    let answers = cx.subscribe(&form, |this, _, answered: &Answered, cx| {
                        if !answered.0.is_empty() {
                            this.failure = answered.0.clone();
                        }
                        cx.notify();
                    });
                    (form, answers)
                });
            }
            // A question of a hidden run brings the window back: `ssh` waits for its answer without a limit.
            if this.phase == Phase::Running && !this.asked.is_empty() {
                this.show(window, cx);
            }
            cx.notify();
        });
    }

    fn run(&mut self, only: Option<BTreeSet<String>>, cx: &mut Context<Self>) {
        (self.phase, self.failure) = (Phase::Running, SharedString::default());
        cx.notify();
        let (this, updater) = (cx.weak_entity(), cx.weak_entity());
        let heard = move |id: &str, next: Progress, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.progress.insert(id.into(), next);
                cx.notify();
            });
        };
        let update = move |item: &Item, said: Said, cx: &mut App| match updater.upgrade() {
            Some(view) => update_item(&view, item.clone(), said, cx),
            None => Task::ready(Err("Closed.".into())),
        };
        let plan = self.plan.clone();
        cx.spawn(async move |this, cx| {
            // It tells of each item at once, so this view has to be free.
            cx.update(|cx| everything::run(&plan, only.as_ref(), Rc::new(update), Rc::new(heard), cx)).await;
            let _ = this.update(cx, |this, cx| {
                this.phase = Phase::Ended;
                query::invalidate("environments", cx);
                this.later(cx, |this, window, cx| this.show(window, cx));
                let end = tally(&this.plan, &this.progress);
                // With something to try again the restart is the user's to choose: it would end this window.
                if end.restart && end.failed.is_empty() {
                    this.count(RESTART_DELAY, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn count(&mut self, from: u32, cx: &mut Context<Self>) {
        self.countdown = Some(from);
        cx.notify();
        self.counting = Some(cx.spawn(async move |this, cx| {
            for left in (0..from).rev() {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let counted = this.update(cx, |this, cx| {
                    this.countdown = Some(left);
                    cx.notify();
                });
                if counted.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| this.restart(cx));
        }));
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        let saved = drafts::flush(cx);
        cx.spawn(async move |this, cx| {
            let installed = async {
                saved.await?;
                cx.update(super::install).await
            };
            if let Err(error) = installed.await {
                let _ = this.update(cx, |this, cx| {
                    (this.countdown, this.counting, this.failure) = (None, None, error.into());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn title(&self, cx: &App) -> SharedString {
        let end = tally(&self.plan, &self.progress);
        match (self.phase, end.total) {
            (Phase::Checking, _) => tr("Checking for updates…", cx),
            (Phase::Running | Phase::Ended, total) => tr_with("{done} of {total} updated", &[("done", &end.done), ("total", &total)], cx),
            (Phase::Ready, 0) if self.plan.skipped.is_empty() => tr("Everything is up to date", cx),
            (Phase::Ready, 0) => tr("Nothing to update", cx),
            (Phase::Ready, 1) => tr("Update 1 computer?", cx),
            (Phase::Ready, total) => tr_with("Update {count} computers?", &[("count", &total)], cx),
        }
    }

    fn content(&mut self, dialog: &Handle, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let end = tally(&self.plan, &self.progress);
        let ready = self.phase == Phase::Ready;
        let description = if ready && end.total > 0 { tr("Nothing changes until you choose Update.", cx) } else { SharedString::default() };
        let question = self
            .form
            .as_ref()
            .zip(self.asked.first())
            .map(|((form, _), asked)| div().flex().flex_col().gap(px(4.)).child(note(tr_with("Question from {host}", &[("host", &asked.host)], cx), cx)).child(form.clone()));
        let machines = (end.total > 0).then(|| {
            let rows = self.plan.machines.iter().map(|machine| {
                let items = machine.items.iter().map(|item| item_row(item, self.progress.get(&item.id), cx));
                sm().id(SharedString::from(machine.id.clone()))
                    .role(Role::ListItem)
                    .aria_label(machine.label.clone())
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .rounded(crate::look::radius::MD)
                    .border_1()
                    .border_color(look(cx).border)
                    .p(px(8.))
                    .child(div().truncate().font_weight(gpui_kit::FontWeight(500.)).child(machine.label.clone()))
                    .children(items)
            });
            div().id("updates").role(Role::List).aria_label(tr("Updates", cx)).flex().flex_col().gap(px(8.)).children(rows)
        });
        let skipped = (!self.plan.skipped.is_empty()).then(|| self.skipped_view(window, cx).into_any_element());
        let does = if ready { effects(&self.plan, &|source| tr(source, cx)) } else { Vec::new() };
        let does = (!does.is_empty()).then(|| {
            let (muted, rows) = (look(cx).text_secondary, does.into_iter());
            let rows = rows.enumerate().map(|(at, effect)| {
                div()
                    .id(("does", at))
                    .role(Role::ListItem)
                    .relative()
                    .pl(px(20.))
                    .child(div().absolute().left(px(8.)).top(px(6.)).size(px(4.)).rounded_full().bg(muted))
                    .child(prose(effect, 12., 16., muted).pretty())
            });
            xs().id("does").role(Role::List).aria_label(tr("What this does", cx)).flex().flex_col().gap(px(4.)).text_color(muted).children(rows)
        });
        let scroll = div()
            .id("scroll")
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_h(window.viewport_size().height * 0.6)
            .overflow_y_scroll()
            .children(question)
            .children(machines)
            .children(skipped)
            .children(does)
            .children((!self.failure.is_empty()).then(|| problem("failure", self.failure.clone(), cx)));
        let buttons = self.buttons(dialog, end, cx);
        div().child(Header::new(dialog).title(self.title(cx)).description(description)).child(body().child(scroll).child(buttons)).into_any_element()
    }

    /// `<details>` with what is left out and why.
    fn skipped_view(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = window.use_keyed_state("skipped-focus", cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
        let (muted, ring) = (look(cx).text_secondary, focus_visible(&focus, window).then_some(look(cx).ring));
        let label = tr_with("Skipped: {count}", &[("count", &self.plan.skipped.len())], cx);
        let summary = div()
            .id("skipped-summary")
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_expanded(self.skipped)
            .track_focus(&focus)
            .tab_index(0)
            .cursor_pointer()
            .when_some(ring, |summary, ring| summary.border_1().border_color(ring).m(px(-1.)))
            .flex()
            .gap(px(2.4))
            .child(triangle(self.skipped, muted))
            .child(label)
            .on_click(cx.listener(|this, _, _, cx| {
                this.skipped = !this.skipped;
                cx.notify();
            }));
        let rows = self.skipped.then(|| {
            let rows = self.plan.skipped.iter().enumerate().map(|(at, each)| {
                let bold = HighlightStyle { font_weight: Some(gpui_kit::FontWeight(500.)), ..HighlightStyle::default() };
                let line = StyledText::new(format!("{}: {}", each.label, each.reason)).with_highlights([(0..each.label.len(), bold)]);
                div().id(("skipped", at)).role(Role::ListItem).aria_label(format!("{}: {}", each.label, each.reason)).child(line)
            });
            div().id("skipped-list").role(Role::List).aria_label(tr("Skipped", cx)).mt(px(4.)).flex().flex_col().gap(px(4.)).children(rows)
        });
        xs().text_color(muted).child(summary).children(rows)
    }

    fn buttons(&self, dialog: &Handle, end: everything::Tally, cx: &mut Context<Self>) -> Div {
        let row = footer().mt(px(16.));
        if let Some(left) = self.countdown {
            let line = if left > 0 { tr_with("Restarting in {seconds}s", &[("seconds", &left)], cx) } else { tr("Restarting…", cx) };
            let later = Button::new("later").variant(Variant::Ghost).disabled(left == 0).label(tr("Later", cx)).on_click(cx.listener(|this, _, _, cx| {
                (this.countdown, this.counting) = (None, None);
                cx.notify();
            }));
            return row
                .child(note(line, cx).id("countdown").role(Role::Status).mr_auto())
                .child(later)
                .child(Button::new("restart").disabled(left == 0).label(tr("Restart now", cx)).on_click(cx.listener(|this, _, _, cx| this.count(0, cx))));
        }
        let away = match self.phase {
            Phase::Running => "Hide",
            Phase::Ended => "Close",
            Phase::Ready if end.total == 0 => "Close",
            _ => "Cancel",
        };
        let closes = dialog.clone();
        let away = Button::new("close").variant(Variant::Ghost).disabled(!self.may_close()).label(tr(away, cx)).on_click(move |_, window, cx| closes.close(window, cx));
        let ended = self.phase == Phase::Ended;
        let failed = end.failed;
        row.child(away)
            .children(
                (ended && !failed.is_empty())
                    .then(|| Button::new("again").variant(Variant::Secondary).label(tr("Try again", cx)).on_click(cx.listener(move |this, _, _, cx| this.run(Some(failed.clone()), cx)))),
            )
            .children((ended && end.restart).then(|| Button::new("restart").label(tr("Restart now", cx)).on_click(cx.listener(|this, _, _, cx| this.count(0, cx)))))
            .children((self.phase == Phase::Ready && end.total > 0).then(|| Button::new("update").label(tr("Update", cx)).on_click(cx.listener(|this, _, _, cx| this.run(None, cx)))))
    }
}

/// Words of 12 px on the baseline of the 14 px beside them.
fn small() -> Div {
    xs().flex_none().mt(px(3.))
}

/// Blink's disclosure triangle before a summary of 12 px.
fn triangle(open: bool, color: Hsla) -> impl IntoElement {
    let draw = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let mut path = PathBuilder::fill();
        let corners = if open { [(0., 0.07), (1., 0.07), (0.5, 0.93)] } else { [(0., 0.), (0.87, 0.5), (0., 1.)] };
        path.add_polygon(&corners.map(|(x, y)| bounds.origin + point(bounds.size.width * x, bounds.size.height * y)), true);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), draw).flex_none().mt(px(4.)).size(px(7.92))
}

fn item_row(item: &Item, progress: Option<&Progress>, cx: &App) -> AnyElement {
    let look = look(cx);
    let (muted, danger) = (look.text_secondary, look.danger);
    let to = item.to.clone().map_or_else(|| tr("newest release", cx), SharedString::from);
    let last = if item.id == APP_ITEM { format!(" · {}", tr("restarts last", cx)) } else { String::new() };
    let state = progress.map(|progress| {
        let (word, color) = match progress {
            Progress::Waiting => ("Waiting", muted),
            Progress::Running(_) => ("Updating", look.foreground),
            Progress::Done(_) => ("Done", look.success),
            Progress::Failed(_) => ("Failed", danger),
        };
        small().text_color(color).child(tr(word, cx))
    });
    let (detail, failed) = match progress {
        Some(Progress::Running(detail) | Progress::Done(detail)) => (detail.clone(), false),
        Some(Progress::Failed(detail)) => (detail.clone(), true),
        _ => (SharedString::default(), false),
    };
    // The web's Inter has no such arrow: on macOS it comes from this font.
    let arrow = cfg!(target_os = "macos").then(|| item.from.len() + 1..item.from.len() + 1 + '→'.len_utf8());
    // The highlight changes nothing: it makes the arrow a run of its own, which a family is given to as a whole.
    let versions = StyledText::new(format!("{} → {to}{last}", item.from))
        .with_highlights(arrow.clone().map(|at| (at, HighlightStyle::default())))
        .with_font_family_overrides(arrow.map(|at| (at, "Lucida Grande".into())));
    div()
        .id(SharedString::from(item.id.clone()))
        .role(Role::Group)
        .aria_label(item.name.clone())
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().flex().gap(px(8.)).child(div().flex_1().min_w_0().truncate().child(item.name.clone())).child(small().text_color(muted).child(versions)).children(state))
        .children((!detail.is_empty()).then(|| {
            let line = xs().id("detail").text_color(if failed { danger } else { muted }).child(words("detail-words", detail.clone(), cx));
            if failed { line.role(Role::Alert).aria_label(detail.clone()) } else { line }
        }))
        .children(OfflineCommand::of(&detail).filter(|_| failed))
        .into_any_element()
}

fn cancel(job: String, cx: &App) {
    host::blocking(move |app| computers::environment_job_cancel(app.state(), job), cx).detach();
}

/// The computers with None for each that answered, or why it did not, and why some may be missing.
type Found = (Vec<(HostView, Option<String>)>, Vec<String>);

async fn find_hosts(this: Entity<UpdateEverything>, mine: usize, cx: &mut AsyncApp) -> Result<Found, String> {
    let dropped = |cx: &AsyncApp| this.read_with(cx, |this, _| this.round != mine);
    let first = cx.update(|cx| host::call(environments::refresh, cx)).await?;
    let listed: Vec<HostView> = first.hosts.into_iter().filter(is_asked).collect();
    // Closed while Tailscale was asked: a job started now would ask its questions in a closed window.
    if listed.is_empty() || dropped(cx) {
        return Ok((Vec::new(), first.notices));
    }
    let asked: Vec<Task<Option<String>>> = listed
        .iter()
        .map(|host| {
            cx.update(|cx| {
                if is_out_of_reach(host) {
                    return Task::ready(Some(tr("Not connected.", cx).to_string()));
                }
                let answers = on_host(&this, Action::Check { id: host.id.clone() }, host.label.clone().into(), Rc::new(|_, _| ()), Some(mine), cx);
                cx.spawn(async move |_| answers.await.err())
            })
        })
        .collect();
    let mut problems = Vec::new();
    for answer in asked {
        problems.push(answer.await);
    }
    if dropped(cx) {
        return Ok((Vec::new(), Vec::new()));
    }
    let view = cx.update(|cx| host::call(environments::refresh, cx)).await?;
    // A check that learned an ssh host's tailnet name lists it under that name from then on.
    let now = |host: HostView| {
        let by_route = || view.hosts.iter().find(|each| host.route.is_some() && each.route == host.route);
        view.hosts.iter().find(|each| each.id == host.id).or_else(by_route).cloned().unwrap_or(host)
    };
    let hosts = listed.into_iter().map(now).zip(problems).collect();
    let notices = view.notices.clone();
    // What the computers said is kept, so the pill in the sidebar knows it too.
    cx.update(|cx| environments::show(view, cx));
    Ok((hosts, notices))
}

/// Runs `action` on a computer, asking here what `ssh` asks: its last words, or why it failed. A check that was closed
/// meanwhile starts no job and leaves none; `round` is its number.
fn on_host(this: &Entity<UpdateEverything>, action: Action, label: SharedString, said: Said, round: Option<usize>, cx: &mut App) -> Task<Result<String, String>> {
    let this = this.clone();
    cx.spawn(async move |cx| {
        let dropped = |cx: &AsyncApp| this.read_with(cx, |this, _| round.is_some_and(|round| this.round != round));
        let plan = cx.update(|cx| host::blocking(move |app| computers::environment_plan(app.state(), app.state(), action), cx)).await?;
        if dropped(cx) {
            return Err("Closed.".into());
        }
        let job = cx.update(|cx| host::blocking(move |app| computers::environment_run(app.clone(), app.state(), app.state(), plan.ticket), cx)).await?;
        this.update(cx, |this, _| this.jobs.insert(job.clone()));
        if dropped(cx) {
            cx.update(|cx| cancel(job.clone(), cx));
        }
        let follow = cx.new(|cx| Follow::new(job.clone(), cx));
        let (ends, end) = async_channel::bounded(1);
        let (view, of) = (this.clone(), job.clone());
        let _watch = cx.update(|cx| {
            cx.observe(&follow, move |follow, cx| {
                let state = follow.read(cx).state.clone();
                if let Some(line) = state.lines.iter().rev().find(|line| !line.text.trim().is_empty()) {
                    said(line.text.clone().into(), cx);
                }
                view.update(cx, |view, cx| view.questions(&of, &label, &state.prompts, cx));
                if let Some(end) = state.end {
                    let _ = ends.try_send(end);
                }
            })
        });
        let end = end.recv().await;
        this.update(cx, |this, cx| {
            this.jobs.remove(&job);
            this.questions(&job, &SharedString::default(), &[], cx);
        });
        match end {
            Ok((true, message)) => Ok(message),
            Ok((false, message)) => Err(message),
            Err(error) => Err(error.to_string()),
        }
    })
}

fn update_item(this: &Entity<UpdateEverything>, item: Item, said: Said, cx: &mut App) -> Task<Result<String, String>> {
    const UNFINISHED: &str = "The update did not finish.";
    match item.kind {
        Kind::Agent => {
            let label = this.read(cx).plan.machines.iter().find(|machine| machine.id == item.machine).map_or_else(|| item.machine.clone().into(), |machine| machine.label.clone());
            on_host(this, Action::AgentUpdate { id: item.machine }, label, said, None, cx)
        }
        Kind::Provider => cx.spawn(async move |cx| {
            let id = item.id.strip_prefix("provider:").unwrap_or(&item.id).to_string();
            let rows: Vec<Release> = maintenance(json!({ "action": "update", "confirmed": true, "versions": { id.clone(): item.to } }), cx).await?;
            let row = rows.into_iter().find(|row| row.id == id).unwrap_or_default();
            if row.error.is_some() || !row.updated {
                return Err(row.error.unwrap_or_else(|| cx.update(|cx| tr(UNFINISHED, cx)).to_string()));
            }
            cx.update(|cx| {
                query::invalidate("provider", cx);
                providers::maintenance::heard(vec![row], true, cx);
            });
            Ok(String::new())
        }),
        Kind::Cli => cx.spawn(async move |cx| {
            let begin = |cx: &mut App| {
                let started = super::run_cli(true, cx);
                cx.spawn(async move |_| Ok(started.await))
            };
            let heard = move |state: &CliUpdate, cx: &mut App| {
                if let Some(line) = state.output.last() {
                    said(line.clone().into(), cx);
                }
            };
            let end = follow(begin, |updates| updates.cli.as_ref(), |state| state.revision, |state| state.status != CliStatus::Running, heard, cx).await?;
            match end.status {
                CliStatus::Updated | CliStatus::UpToDate => Ok(end.message.unwrap_or_default()),
                _ => Err(end.message.unwrap_or_else(|| cx.update(|cx| tr(UNFINISHED, cx)).to_string())),
            }
        }),
        Kind::App => cx.spawn(async move |cx| {
            let heard = move |state: &UpdateState, cx: &mut App| {
                let line = if state.status == Status::Downloading {
                    tr_with("Downloading {percent}%", &[("percent", &(state.download_percent.unwrap_or_default() as u32))], cx)
                } else {
                    SharedString::default()
                };
                said(line, cx);
            };
            let ended = |state: &UpdateState| !matches!(state.status, Status::Downloading | Status::Verifying);
            let end = follow(super::download, |updates| updates.app.as_ref(), |state| state.revision, ended, heard, cx).await?;
            if end.status != Status::Downloaded {
                return Err(end.message.unwrap_or_else(|| cx.update(|cx| tr(UNFINISHED, cx)).to_string()));
            }
            Ok(cx.update(|cx| tr("Ready. Restarts last.", cx)).to_string())
        }),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, VisualTestContext};

    use super::super::super::stage::{Stage, press, says, stage, until, wait};
    use super::everything::{Machine, Skipped};
    use super::*;

    fn item(id: &str, kind: Kind, name: &'static str) -> Item {
        Item { id: id.into(), kind, machine: "local".into(), name: name.into(), from: "1.0.0".into(), to: Some("1.1.0".into()) }
    }

    /// The dialog with `items` found for this computer.
    fn found(items: Vec<Item>, cx: &mut TestAppContext) -> (Stage, Entity<UpdateEverything>, &mut VisualTestContext) {
        let (stage, cx) = stage(cx, Vec::new(), |app, root| assert!(app.manage(app_updates::init(app, root, false))), |_, _| None);
        let machines = if items.is_empty() { Vec::new() } else { vec![Machine { id: "local".into(), label: "This computer".into(), items }] };
        let plan = Plan { machines, skipped: vec![Skipped { label: "studio".into(), reason: "Not connected.".into() }] };
        let view = cx.update(|window, cx| sample(plan, Phase::Ready, Progresses::default(), window, cx));
        (stage, view, cx)
    }

    #[gpui_kit::test]
    fn the_plan_is_shown_before_anything_changes(cx: &mut TestAppContext) {
        let (_stage, _, cx) = found(vec![item(APP_ITEM, Kind::App, "Agent")], cx);
        for line in ["Update 1 computer?", "Nothing changes until you choose Update.", "This computer", "1.0.0 → 1.1.0 · restarts last", "Skipped: 1"] {
            assert!(says(line, cx), "{line}");
        }
        assert!(!says("studio: Not connected.", cx));
        press("Skipped: 1", cx);
        assert!(says("studio: Not connected.", cx));
        press("Cancel", cx);
        wait(cx, 500);
        assert!(!says("Update 1 computer?", cx));
    }

    #[gpui_kit::test]
    fn update_starts_what_the_plan_lists(cx: &mut TestAppContext) {
        let (_stage, _, cx) = found(vec![item(APP_ITEM, Kind::App, "Agent")], cx);
        press("Update", cx);
        // There is no release to download here, so it ends at once and can be tried again.
        until(cx, |cx| says("0 of 1 updated", cx) && says("Try again", cx));
    }

    #[gpui_kit::test]
    fn with_nothing_found_there_is_nothing_to_press_but_close(cx: &mut TestAppContext) {
        let (_stage, _, cx) = found(Vec::new(), cx);
        assert!(says("Nothing to update", cx) && says("Close", cx) && !says("Nothing changes until", cx));
    }

    #[gpui_kit::test]
    fn the_restart_counts_down_and_can_wait(cx: &mut TestAppContext) {
        let (_stage, view, cx) = found(vec![item(APP_ITEM, Kind::App, "Agent")], cx);
        view.update(cx, |view, cx| {
            view.phase = Phase::Ended;
            view.progress.insert(APP_ITEM.into(), Progress::Done("Ready. Restarts last.".into()));
            view.count(5, cx);
        });
        assert!(says("1 of 1 updated", cx) && says("Restarting in 5s", cx));
        wait(cx, 1000);
        assert!(says("Restarting in 4s", cx));
        press("Later", cx);
        wait(cx, 10_000);
        assert!(!says("Restarting", cx) && says("Restart now", cx));
    }

    #[gpui_kit::test]
    fn a_failed_update_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
        let (_stage, view, cx) = found(vec![item("provider:codex", Kind::Provider, "Codex"), item("cli", Kind::Cli, "Agent CLI")], cx);
        view.update(cx, |view, cx| {
            view.phase = Phase::Ended;
            view.progress.insert("provider:codex".into(), Progress::Failed("npm is missing.".into()));
            view.progress.insert("cli".into(), Progress::Done(String::new().into()));
            cx.notify();
        });
        assert!(says("npm is missing.", cx) && says("Try again", cx) && !says("Restart now", cx));
    }
}
