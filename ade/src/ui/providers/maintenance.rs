//! Checks for newer releases of the agents' CLIs, and their updates: a switch among the diagnostics, all of it on the
//! page of the providers. Only global npm installs of this computer take part.

use std::time::Duration;

use ade_host::background::background_schedule;
use ade_host::providers::maintenance::provider_maintenance;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Global, Role, SharedString, Subscription, Task, Window, div, px};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::host;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::settings::background::repeat_while_idle;
use crate::ui::settings::layout::{Frame, anchor};
use crate::ui::settings::policy;

const OPTIONS: &str = "provider-maintenance";

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
struct Options {
    checks: bool,
    automatic: bool,
    seconds: u64,
    locked: bool,
}

/// The CLI of an agent as the last check or update left it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Release {
    pub id: String,
    pub package: String,
    pub current: String,
    pub latest: Option<String>,
    #[serde(default)]
    pub updated: bool,
    pub error: Option<String>,
}

impl Release {
    fn waits(&self) -> bool {
        self.latest.is_some() && !self.updated && self.error.is_none()
    }
}

/// `rows` with the ones that were just updated in place of the ones before.
fn merged(rows: &[Release], updated: Vec<Release>) -> Vec<Release> {
    rows.iter().filter(|row| !updated.iter().any(|new| new.id == row.id)).cloned().chain(updated.iter().cloned()).collect()
}

/// What the user is asked before packages are installed.
#[derive(Clone)]
enum Asked {
    Automatic,
    These(Vec<Release>),
}

/// The options, what the last check found and what is under way, one for the whole app.
struct Maintenance {
    options: Held<Options>,
    rows: Option<Vec<Release>>,
    asked: Option<Asked>,
    saving: bool,
    running: bool,
    problem: SharedString,
    _changes: Subscription,
}

struct Kept(Entity<Maintenance>);

impl Global for Kept {}

async fn ask<T: DeserializeOwned>(app: ade_host::shell::AppHandle, request: Value) -> Result<T, String> {
    serde_json::from_value(provider_maintenance(app, request).await?).map_err(|error| error.to_string())
}

fn maintenance(cx: &mut App) -> Entity<Maintenance> {
    if let Some(kept) = cx.try_global::<Kept>() {
        return kept.0.clone();
    }
    let options = query::query(OPTIONS, |app| ask::<Options>(app, json!({ "action": "read" })), cx);
    let kept = cx.new(|cx| Maintenance { _changes: query::watch(&options, cx), options, rows: None, asked: None, saving: false, running: false, problem: "".into() });
    cx.set_global(Kept(kept.clone()));
    kept
}

impl Maintenance {
    fn options(&self, cx: &App) -> Option<Options> {
        self.options.data(cx).map(|options| **options)
    }

    fn take(&mut self, rows: Vec<Release>, cx: &mut Context<Maintenance>) {
        if rows.iter().any(|row| row.updated) {
            query::invalidate("providers", cx);
            query::invalidate("provider-status", cx);
        }
        self.rows = Some(rows);
        cx.notify();
    }

    /// What a check found, or with `updated` what an update of some of them left.
    fn heard(&mut self, rows: Vec<Release>, updated: bool, cx: &mut Context<Maintenance>) {
        let rows = if updated { merged(self.rows.as_deref().unwrap_or_default(), rows) } else { rows };
        self.take(rows, cx);
    }

    fn save(&mut self, change: impl FnOnce(&mut Value), cx: &mut Context<Maintenance>) {
        let Some(options) = self.options(cx) else { return };
        let mut request = json!({ "action": "save", "checks": options.checks, "automatic": options.automatic, "seconds": options.seconds });
        change(&mut request);
        (self.saving, self.problem) = (true, "".into());
        cx.notify();
        let saved = host::call(move |app| ask::<Options>(app, request), cx);
        cx.spawn(async move |this, cx| {
            let answer = saved.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match answer {
                    Ok(options) => {
                        this.asked = None;
                        if !options.checks {
                            this.rows = None;
                        }
                        query::set(OPTIONS, options, cx);
                        query::invalidate("provider-status", cx);
                    }
                    Err(error) => this.problem = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Looks for newer releases, or installs `chosen`.
    fn run(&mut self, chosen: Option<Vec<Release>>, cx: &mut Context<Maintenance>) {
        let updates = chosen.is_some();
        let request = match chosen {
            Some(chosen) => {
                let versions: serde_json::Map<String, Value> = chosen.into_iter().map(|row| (row.id, json!(row.latest))).collect();
                json!({ "action": "update", "confirmed": true, "versions": versions })
            }
            None => json!({ "action": "check" }),
        };
        (self.running, self.problem) = (true, "".into());
        cx.notify();
        let ran = host::call(move |app| ask::<Vec<Release>>(app, request), cx);
        cx.spawn(async move |this, cx| {
            let answer = ran.await;
            let _ = this.update(cx, |this, cx| {
                (this.running, this.asked) = (false, None);
                match answer {
                    Ok(rows) => this.heard(rows, updates, cx),
                    Err(error) => this.problem = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// Installs what is new by itself for as long as the task is held, when the user let it: only while agents are idle,
/// and once an hour at most.
pub fn automatic(cx: &mut App) -> Task<()> {
    let kept = maintenance(cx);
    cx.spawn(async move |cx| {
        let mut turns: Option<(u64, Task<()>)> = None;
        loop {
            // The profile of the background work turns it off, holds it or spreads it further.
            let schedule = cx.update(|cx| host::call(background_schedule, cx)).await.ok();
            let least = schedule.map(|now| u64::from(now.health_check_seconds)).filter(|seconds| *seconds > 0);
            cx.update(|cx| {
                let options = kept.read(cx).options(cx).filter(|options| options.automatic);
                let every = options.zip(least).map(|(options, least)| options.seconds.max(3600).max(least));
                if turns.as_ref().map(|(every, _)| *every) != every {
                    let (free, run) = (kept.clone(), kept.clone());
                    turns = every.map(|every| (every, repeat_while_idle(Duration::from_secs(every), move |cx| !free.read(cx).saving && !free.read(cx).running, move |cx| update(&run, cx), cx)));
                }
            });
            cx.background_executor().timer(Duration::from_secs(60)).await;
        }
    })
}

fn update(kept: &Entity<Maintenance>, cx: &mut App) -> Task<Result<(), String>> {
    let (kept, ran) = (kept.clone(), host::call(|app| ask::<Vec<Release>>(app, json!({ "action": "auto" })), cx));
    cx.spawn(async move |cx| {
        let rows = ran.await?;
        if !rows.is_empty() {
            cx.update(|cx| kept.update(cx, |kept, cx| kept.take(rows, cx)));
        }
        Ok(())
    })
}

const INTERVALS: [(u64, &str); 5] = [(0, "Use background profile"), (60, "1 minute"), (300, "5 minutes"), (900, "15 minutes"), (3600, "1 hour")];

/// `label` beside `control`.
fn line(label: SharedString, control: impl IntoElement) -> Div {
    div().flex().flex_wrap().items_center().justify_between().gap(px(8.)).child(label).child(control)
}

fn hint(words: &str, cx: &App) -> Div {
    text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(tr(words, cx))
}

/// Drawn again whenever anything of it changes.
fn follow(window: &mut Window, cx: &mut App) -> Entity<Maintenance> {
    let kept = maintenance(cx);
    let of = kept.clone();
    window.use_keyed_state("follows maintenance", cx, move |_, cx: &mut Context<Subscription>| cx.observe(&of, |_, _, cx| cx.notify()));
    kept
}

/// Whether the checks are on, None until it is known, and the least seconds between two of them.
pub(super) fn wanted(window: &mut Window, cx: &mut App) -> (Option<bool>, u64) {
    let options = follow(window, cx).read(cx).options(cx);
    (options.map(|options| options.checks), options.map_or(0, |options| options.seconds))
}

/// The switch of the checks with what it does, and what went wrong.
fn controls(kept: &Entity<Maintenance>, options: Options, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let busy = kept.read(cx).saving || kept.read(cx).running;
    let label = tr("Provider update checks", cx);
    let flip = kept.clone();
    let switch = Switch::new("provider-checks", options.checks).name(label.clone()).disabled(options.locked || busy).on_change(move |on, _, cx| flip.update(cx, |kept, cx| kept.save(|request| request["checks"] = json!(on), cx)));
    let problem = kept.read(cx).problem.clone();
    let problem = (!problem.is_empty()).then(|| div().id("maintenance-problem").role(Role::Alert).aria_label(problem.clone()).child(policy::linked("maintenance-problem-text", problem, cx)));
    let mut lines = vec![line(label, switch).into_any_element(), hint("Turning checks off also stops model catalog refreshes and automatic CLI updates.", cx).into_any_element()];
    lines.extend(options.locked.then(|| policy::managed_by(window, cx)).flatten());
    lines.extend(problem.map(IntoElement::into_any_element));
    lines
}

fn read(kept: &Entity<Maintenance>, cx: &App) -> Result<Option<Options>, AnyElement> {
    let error = kept.read(cx).options.error(cx).cloned();
    match (kept.read(cx).options(cx), error) {
        (None, Some(error)) => Err(text(div(), 400, 14., 20.).id("maintenance-unread").role(Role::Alert).aria_label(error.clone()).child(error).into_any_element()),
        (options, _) => Ok(options),
    }
}

/// Keeps what "Update everything" found, or with `updated` what it installed.
pub fn heard(rows: Vec<Release>, updated: bool, cx: &mut App) {
    maintenance(cx).update(cx, |kept, cx| kept.heard(rows, updated, cx));
}

/// Whether the last check of the agents' own programs found a newer release that is not installed. Asks nothing.
pub fn update_known(cx: &App) -> bool {
    cx.try_global::<Kept>().is_some_and(|kept| kept.0.read(cx).rows.iter().flatten().any(Release::waits))
}

/// The switch alone, as the diagnostics have it.
pub fn checks(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let kept = follow(window, cx);
    let options = match read(&kept, cx) {
        Ok(options) => options?,
        Err(problem) => return Some(problem),
    };
    let lines = controls(&kept, options, window, cx);
    Some(anchor(text(div(), 400, 14., 20.).my(px(12.)).flex().flex_col().gap(px(8.)).children(lines), "provider-update-checks", window, cx).into_any_element())
}

/// The fold at the foot of the page of the providers.
pub fn fold(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let kept = follow(window, cx);
    let options = match read(&kept, cx) {
        Ok(options) => options?,
        Err(problem) => return Some(problem),
    };
    let open = window.use_keyed_state("maintenance-open", cx, |_, _| false);
    let shown = *open.read(cx);
    let name = tr("Provider maintenance", cx);
    let summary = crate::ui::settings::layout::press("maintenance", name.clone(), radius::SM, 1., window, cx);
    // The marker of a list, as the web's fold has it.
    let summary = text(summary, 500, 14., 20.).justify_start().gap(px(4.)).aria_expanded(shown).child(if shown { "▾" } else { "▸" }).child(name).on_click(move |_, _, cx| {
        open.update(cx, |open, cx| {
            *open = !*open;
            cx.notify();
        })
    });
    let inset = Frame::of(window, cx).inset;
    let lines = if shown { opened(&kept, options, window, cx) } else { Vec::new() };
    Some(text(div(), 400, 14., 20.).mx(px(inset)).flex().flex_col().gap(px(8.)).child(div().flex().child(summary)).children(lines).into_any_element())
}

fn opened(kept: &Entity<Maintenance>, options: Options, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let mut lines = controls(kept, options, window, cx);
    let state = kept.read(cx);
    let (rows, asked, running, busy) = (state.rows.clone(), state.asked.clone(), state.running, state.saving || state.running);
    let disabled = options.locked || busy;

    let every = tr("Health refresh interval", cx);
    let choices = INTERVALS.map(|(seconds, label)| Choice::new(seconds.to_string(), tr(label, cx)));
    let choose = kept.clone();
    let select = Select::new("health-interval", every.clone(), options.seconds.to_string()).options(choices).disabled(disabled).w_auto().px(px(8.)).on_change(move |value, _, cx| {
        let seconds: u64 = value.parse().unwrap_or(0);
        choose.update(cx, |kept, cx| kept.save(|request| request["seconds"] = json!(seconds), cx));
    });
    lines.push(line(every, select).into_any_element());
    lines.push(hint("The background profile can pause checks or require a longer interval.", cx).into_any_element());

    let name = tr("Automatically update provider CLIs", cx);
    let flip = kept.clone();
    let switch = Switch::new("automatic-updates", options.automatic).name(name.clone()).disabled(disabled || !options.checks).on_change(move |on, _, cx| {
        flip.update(cx, |kept, cx| {
            if on {
                kept.asked = Some(Asked::Automatic);
                cx.notify();
            } else {
                kept.save(|request| request["automatic"] = json!(false), cx);
            }
        })
    });
    lines.push(line(name, switch).into_any_element());
    lines.push(hint("Only recognized global npm installs on this device are eligible. Other package managers, custom binaries and remote hosts need separate updates.", cx).into_any_element());
    if !options.checks {
        return lines;
    }

    let available: Vec<Release> = rows.iter().flatten().filter(|row| row.waits()).cloned().collect();
    let asks = |kept: &Entity<Maintenance>, these: Vec<Release>| {
        let kept = kept.clone();
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            kept.update(cx, |kept, cx| {
                kept.asked = Some(Asked::These(these.clone()));
                cx.notify();
            })
        }
    };
    let check = kept.clone();
    let check = Button::new("check-updates").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Check for CLI updates", cx)).disabled(disabled || asked.is_some()).on_click(move |_, _, cx| check.update(cx, |kept, cx| kept.run(None, cx)));
    let all = (!available.is_empty()).then(|| Button::new("update-all").size_of(Size::Sm).label(tr("Update all", cx)).disabled(disabled || asked.is_some()).on_click(asks(kept, available)));
    lines.push(div().flex().flex_wrap().gap(px(8.)).child(check).children(all).into_any_element());
    let status = |id: &'static str, words: &str, cx: &App| div().id(id).role(Role::Status).child(tr(words, cx)).into_any_element();
    if running {
        lines.push(status("checking", "Checking provider installations…", cx));
    }
    if rows.as_ref().is_some_and(Vec::is_empty) {
        lines.push(status("no-updates", "No eligible updates found.", cx));
    }
    for (at, row) in rows.into_iter().flatten().enumerate() {
        let latest = row.latest.as_ref().map(|latest| format!(" → {latest}")).unwrap_or_default();
        let words = div().child(format!("{} {}{latest}", row.package, row.current));
        let state = match &row.error {
            Some(error) => div().id(("release-error", at)).role(Role::Alert).child(error.clone()).into_any_element(),
            None if row.updated => div().id(("updated", at)).role(Role::Status).child(tr("Updated", cx)).into_any_element(),
            None => Button::new(("update", at)).size_of(Size::Sm).variant(Variant::Secondary).label(tr("Update now", cx)).disabled(disabled || asked.is_some()).on_click(asks(kept, vec![row.clone()])).into_any_element(),
        };
        lines.push(div().flex().flex_wrap().items_center().gap(px(8.)).child(words).child(state).into_any_element());
    }
    lines.extend(asked.map(|asked| confirm(kept, asked, disabled, busy, cx)));
    lines
}

fn confirm(kept: &Entity<Maintenance>, asked: Asked, disabled: bool, busy: bool, cx: &App) -> AnyElement {
    let question: SharedString = match &asked {
        Asked::Automatic => tr("Install global npm updates automatically after 24 hours, only while agents are idle? Failed updates retry once a day later.", cx),
        Asked::These(rows) => {
            let packages: Vec<String> = rows.iter().map(|row| format!("{}@{}", row.package, row.latest.as_deref().unwrap_or_default())).collect();
            format!("{} {}", tr("Install these global npm updates?", cx), packages.join(", ")).into()
        }
    };
    let (go, back) = (kept.clone(), kept.clone());
    let yes = Button::new("confirm-updates").size_of(Size::Sm).label(tr("Confirm updates", cx)).disabled(disabled).on_click(move |_, _, cx| {
        go.update(cx, |kept, cx| match asked.clone() {
            Asked::Automatic => kept.save(|request| (request["automatic"], request["confirmed"]) = (json!(true), json!(true)), cx),
            Asked::These(rows) => kept.run(Some(rows), cx),
        })
    });
    let no = Button::new("cancel-updates").size_of(Size::Sm).variant(Variant::Ghost).label(tr("Cancel", cx)).disabled(busy).on_click(move |_, _, cx| {
        back.update(cx, |kept, cx| {
            kept.asked = None;
            cx.notify();
        })
    });
    let warning = tr("Packages may run installation scripts with your account’s permissions.", cx);
    div()
        .id("confirm-provider-updates")
        .role(Role::Group)
        .aria_label(tr("Confirm provider updates", cx))
        .flex()
        .flex_col()
        .gap(px(8.))
        .rounded(radius::MD)
        .border_1()
        .border_color(look(cx).border)
        .p(px(12.))
        .child(div().child(question))
        .child(div().child(warning))
        .child(div().flex().gap(px(8.)).child(yes).child(no))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(id: &str, latest: Option<&str>, updated: bool) -> Release {
        Release { id: id.into(), package: id.into(), current: "1.0.0".into(), latest: latest.map(Into::into), updated, error: None }
    }

    #[test]
    fn an_update_takes_the_place_of_its_row_and_no_longer_waits() {
        let rows = [release("codex", Some("2.0.0"), false), release("gemini", Some("3.0.0"), false)];
        let next = merged(&rows, vec![release("codex", Some("2.0.0"), true)]);
        assert_eq!(next, [rows[1].clone(), release("codex", Some("2.0.0"), true)]);
        assert_eq!(next.iter().filter(|row| row.waits()).count(), 1);
        let read: Release = serde_json::from_value(json!({ "id": "a", "package": "a", "current": "1.0.0", "error": "Could not read the npm release." })).unwrap();
        assert!(!read.waits());
    }
}
