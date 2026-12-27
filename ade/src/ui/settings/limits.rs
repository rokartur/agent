//! What new sessions of the Agent CLI keep to on this device: its saved sessions, subagents, account limits and the
//! Headroom service (`settings-session-limits.tsx`), and the document they and the agent's defaults are read from.

use std::rc::Rc;

use ade_host::tool_settings::{ProviderRouting, RoutingEdit, provider_routing};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Global, SharedString, Window, div, px};
use serde_json::Value;

use super::device::select;
use super::forms::{Confirm, Draft, Line, confirm, line};
use super::layout::{Group as Rows, Row, Section, follow};
use super::policy;
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::select::{Choice, Select};

/// The key every reader of the CLI's preferences shares, with [`routing`]'s type.
pub const ROUTING: &str = "provider-routing";

fn written(answer: Result<ProviderRouting, String>) -> Result<Value, String> {
    serde_json::to_value(answer?).map_err(|error| error.to_string())
}

/// The CLI's preferences as `provider_routing` answers them.
pub fn routing(cx: &mut App) -> Held<Value> {
    query::query(ROUTING, |app| async move { written(provider_routing(app.state(), None).await) }, cx)
}

/// What one part of the page is changing in the CLI's preferences.
#[derive(Default)]
pub struct Saving {
    pub busy: bool,
    pub error: SharedString,
}

/// The changes of each part, by its name: rows that go away with a change still show the next ones its error.
#[derive(Default)]
struct Savings(std::collections::HashMap<&'static str, Entity<Saving>>);

impl Global for Savings {}

pub fn saving(part: &'static str, cx: &mut App) -> Entity<Saving> {
    if let Some(saving) = cx.default_global::<Savings>().0.get(part) {
        return saving.clone();
    }
    let saving = cx.new(|_| Saving::default());
    cx.global_mut::<Savings>().0.insert(part, saving.clone());
    saving
}

/// Writes one change for `part`; `done` runs once it is kept.
pub fn save(part: &'static str, change: RoutingEdit, done: impl FnOnce(&mut App) + 'static, cx: &mut App) -> gpui_kit::Task<Result<(), String>> {
    let saving = saving(part, cx);
    saving.update(cx, |saving, _| *saving = Saving { busy: true, error: SharedString::default() });
    cx.refresh_windows();
    let answer = crate::host::call(|app| async move { written(provider_routing(app.state(), Some(change)).await) }, cx);
    cx.spawn(async move |cx| {
        let answer = answer.await;
        cx.update(|cx| {
            let answer = answer.map(|data| query::set(ROUTING, data, cx)).map_err(|error| tr(&error, cx).to_string());
            saving.update(cx, |saving, _| *saving = Saving { busy: false, error: answer.clone().err().unwrap_or_default().into() });
            if answer.is_ok() {
                done(cx);
            }
            cx.refresh_windows();
            answer
        })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    PruneSessions,
    Accounts,
    Subagents,
    HeadroomEnv,
}

impl Group {
    pub fn key(self) -> &'static str {
        match self {
            Group::PruneSessions => "prune_sessions",
            Group::Accounts => "accounts",
            Group::Subagents => "subagents",
            Group::HeadroomEnv => "headroom_env",
        }
    }
}

/// One group of the limits as it is now.
pub struct Limits {
    pub group: Group,
    pub data: Value,
    pub managed: bool,
    /// Nothing can be changed: the policy says so, the scope does, or a change is on its way.
    pub disabled: bool,
    pub error: SharedString,
}

/// None until the CLI's preferences are read, or where they cannot be.
pub fn limits(group: Group, locked: bool, window: &mut Window, cx: &mut App) -> Option<Limits> {
    let held = routing(cx);
    follow(&held, window, cx);
    let data = held.data(cx)?.clone();
    let managed = data["managed"] == true || data["locked"].as_array().is_some_and(|keys| keys.iter().any(|key| key == group.key()));
    let saving = saving(group.key(), cx);
    let saving = saving.read(cx);
    Some(Limits { group, data: data["limits"].clone(), managed, disabled: locked || managed || saving.busy, error: saving.error.clone() })
}

impl Limits {
    fn text(&self, field: &str) -> String {
        self.data[field].as_str().unwrap_or_default().to_string()
    }
}

pub fn save_limit(group: Group, field: impl Into<String>, value: Option<String>, cx: &mut App) -> gpui_kit::Task<Result<(), String>> {
    save(group.key(), RoutingEdit::Limit { key: group.key().into(), field: field.into(), value }, |_| {}, cx)
}

/// What a limit's field takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Count,
    Limit,
    Percent,
    Model,
}

fn whole(typed: &str) -> Option<u64> {
    (!typed.is_empty() && typed.len() <= 20 && typed.bytes().all(|byte| byte.is_ascii_digit())).then(|| typed.parse().ok()).flatten()
}

fn valid(kind: Kind, typed: &str) -> bool {
    match kind {
        Kind::Model => true,
        Kind::Limit if typed == "unlimited" => true,
        Kind::Percent => whole(typed).is_some_and(|number| number <= 100),
        Kind::Count | Kind::Limit => whole(typed).is_some_and(|number| number > 0),
    }
}

/// A field of `limits` with its Save.
pub fn field(limits: &Limits, field: &str, name: SharedString, description: SharedString, kind: Kind, window: &mut Window, cx: &mut App) -> AnyElement {
    let stored = limits.text(field);
    let (group, key, now) = (limits.group, field.to_string(), stored.clone());
    let form = Line {
        id: format!("{} {field}", group.key()).into(),
        name: name.clone(),
        stored: stored.into(),
        placeholder: SharedString::default(),
        button: tr("Save", cx),
        says: tr_with("Save {setting}", &[("setting", &name)], cx),
        disabled: limits.disabled,
    };
    let form = line(
        form,
        move |typed| valid(kind, typed),
        move |typed| valid(kind, typed) && typed.trim() != now,
        move |typed, _, _, cx| save_limit(group, key.clone(), Some(typed.trim().into()), cx).detach(),
        window,
        cx,
    );
    Row::new(name).description(description).child(form).into_any_element()
}

/// A choice among `values`, each with its label.
fn choice(name: SharedString, description: SharedString, value: String, values: Vec<(String, SharedString)>, disabled: bool, choose: impl Fn(&str, &mut App) + 'static) -> AnyElement {
    let values: Rc<Vec<(String, SharedString)>> = Rc::new(values);
    let now = values.iter().position(|(known, _)| *known == value).unwrap_or(usize::MAX);
    let options = values.iter().enumerate().map(|(at, (_, label))| (at, label.clone())).collect();
    let control = select(name.clone(), now, options, disabled, move |at, cx| choose(&values[at].0, cx));
    Row::new(name).description(description).control(control).into_any_element()
}

pub fn section(group: Group, locked: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let limits = limits(group, locked, window, cx)?;
    let disabled = limits.disabled;
    let (title, rows) = match group {
        Group::PruneSessions => ("Saved CLI sessions", vec![prune(&limits, cx)]),
        Group::Subagents => {
            let efforts = ["off", "minimal", "low", "medium", "high", "xhigh", "max"].map(|value| (value.to_string(), tr(value, cx))).to_vec();
            let mut field = |id: &str, name: &str, words: &str, kind| {
                let (name, words) = (tr(name, cx), tr(words, cx));
                self::field(&limits, id, name, words, kind, window, cx)
            };
            let concurrency = field("concurrency", "Foreground concurrency", "Run this many children at once. Background requests start all children together.", Kind::Count);
            let model = field("model", "Subagent model", "Leave empty to use the parent model when the child names none.", Kind::Model);
            let running = field("max_running", "Running children per session", "Enter a positive whole number or unlimited.", Kind::Limit);
            let started = "Limit concurrent StartSession calls from one session. Enter a positive whole number or unlimited.";
            let started = field("max_sessions", "Sessions started on this machine", started, Kind::Limit);
            let effort = choice(tr("Implementation effort", cx), tr("Reasoning level for implementation tasks.", cx), limits.text("implementation_effort"), efforts, disabled, |value, cx| {
                save_limit(Group::Subagents, "implementation_effort", Some(value.into()), cx).detach();
            });
            ("Agent CLI subagents", vec![concurrency, effort, model, running, started])
        }
        Group::Accounts => ("Agent CLI account limits", accounts(&limits, window, cx)),
        Group::HeadroomEnv => ("Headroom service", vec![environment(&limits, window, cx)]),
    };
    let managed = if limits.managed { policy::managed_by(window, cx) } else { None };
    let words = div().child(tr("Applies to new Agent CLI sessions on this device.", cx)).children(managed);
    let error = (!limits.error.is_empty()).then(|| super::layout::problem(limits.error.clone(), cx));
    Some(Section::new(tr(title, cx)).id(format!("agent-{}", group.key())).description(words).child(Rows::new().children(rows)).children(error).into_any_element())
}

const PERIODS: [&str; 6] = ["never", "24h", "3d", "7d", "14d", "30d"];

/// A period is asked about before it deletes anything; Never is not.
fn prune(limits: &Limits, cx: &mut App) -> AnyElement {
    let now = PERIODS.iter().position(|period| *period == limits.text("prune_sessions")).unwrap_or(0);
    let options = PERIODS.iter().enumerate().map(|(at, period)| Choice::new(at.to_string(), tr(period, cx)));
    let name = tr("Delete inactive sessions after", cx);
    let control = Select::new("select", name.clone(), now.to_string()).options(options).disabled(limits.disabled).min_w(px(160.)).on_change(|at, window, cx| {
        let period = at.parse().ok().and_then(|at: usize| PERIODS.get(at)).copied().unwrap_or("never");
        let write = move |cx: &mut App| save_limit(Group::PruneSessions, "", Some(period.into()), cx);
        if period == "never" {
            return write(cx).detach();
        }
        let words = "Starting the CLI will permanently delete closed sessions untouched for {period}, including their saved files.";
        let ask = Confirm { title: tr("Enable automatic deletion?", cx), description: tr_with(words, &[("period", &period)], cx), button: tr("Enable deletion", cx), danger: true };
        confirm(ask, move |_, cx| write(cx), window, cx);
    });
    Row::new(name).description(tr("The CLI deletes old saved sessions at startup. Open sessions are kept.", cx)).control(control).into_any_element()
}

fn accounts(limits: &Limits, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let policies = ["least-used", "block", "other-provider"].map(|value| (value.to_string(), tr(value, cx))).to_vec();
    let words = tr("Choose the least used account, block the request or switch providers.", cx);
    let over = choice(tr("All accounts over the limit", cx), words, limits.text("when_all_over_limit"), policies, limits.disabled, |value, cx| {
        save_limit(Group::Accounts, "when_all_over_limit", Some(value.into()), cx).detach();
    });
    let words = tr("Choose a model on another provider. Setting it also redirects requests after retries on server or network failures.", cx);
    let fallback = field(limits, "fallback_model", tr("Fallback model", cx), words, Kind::Model, window, cx);
    let mut rows = vec![over, fallback];
    if limits.text("start_on") == "order" {
        for (provider, names) in limits.data["accounts"].as_object().into_iter().flatten() {
            let names: Vec<String> = names.as_array().into_iter().flatten().filter_map(|name| Some(name.as_str()?.to_string())).collect();
            let kept = limits.data["defaults"][provider].as_str().unwrap_or_default().to_string();
            let values = std::iter::once((String::new(), tr("Account order", cx))).chain(names.into_iter().map(|name| (name.clone(), name.into()))).collect();
            let key = format!("default:{provider}");
            let name = tr_with("Default account for {provider}", &[("provider", provider)], cx);
            rows.push(choice(name, tr("Tried first while below the limit.", cx), kept, values, limits.disabled, move |name, cx| {
                save_limit(Group::Accounts, key.clone(), (!name.is_empty()).then(|| name.into()), cx).detach();
            }));
        }
    }
    rows
}

fn variable(name: &str) -> bool {
    let rest = name.strip_prefix("HEADROOM_").unwrap_or_default();
    !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_') && !["HEADROOM_PORT", "HEADROOM_HOST"].contains(&name)
}

fn environment(limits: &Limits, window: &mut Window, cx: &mut App) -> AnyElement {
    let names: Vec<String> = limits.data["headroom_keys"].as_array().into_iter().flatten().filter_map(|name| Some(name.as_str()?.to_string())).collect();
    let name = Draft::of("headroom name", "", "HEADROOM_TOOL_SEARCH", window, cx);
    let value = Draft::of("headroom value", "", "", window, cx);
    value.read(cx).input.clone().update(cx, |input, cx| input.set_masked(true, window, cx));
    let typed = Draft::text(&name, cx);
    let able = variable(&typed) && !limits.disabled;
    let submit: Rc<dyn Fn(String, &mut Window, &mut App)> = {
        let (name, value) = (name.clone(), value.clone());
        Rc::new(move |_, window, cx| {
            let (field, secret) = (Draft::text(&name, cx), Draft::text(&value, cx));
            let (kept, name, value) = (save_limit(Group::HeadroomEnv, field, Some(secret), cx), name.clone(), value.clone());
            window
                .spawn(cx, async move |cx| {
                    if kept.await.is_ok() {
                        let _ = cx.update(|window, cx| {
                            Draft::clear(&value, window, cx);
                            Draft::clear(&name, window, cx);
                        });
                    }
                })
                .detach();
        })
    };
    for draft in [&name, &value] {
        Draft::on_submit(draft, able.then(|| submit.clone()), cx);
    }
    let label = if names.contains(&typed) { tr("Replace variable", cx) } else { tr("Add variable", cx) };
    let form = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(Input::new(&name.read(cx).input.clone(), tr("Variable name", cx)).labelled().invalid(!typed.is_empty() && !variable(&typed)).disabled(limits.disabled))
        .child(Input::new(&value.read(cx).input.clone(), tr("New variable value", cx)).labelled().disabled(limits.disabled))
        .child(Button::new("add").variant(Variant::Secondary).size_of(Size::Sm).label(label).disabled(!able).on_click(move |_, window, cx| submit(String::new(), window, cx)));
    let disabled = limits.disabled;
    let rows: Vec<_> = names
        .into_iter()
        .map(|entry| {
            let says = tr_with("Remove variable {name}", &[("name", &entry)], cx);
            removable(entry.clone(), tr("Remove", cx), says, disabled, move |_, cx| save_limit(Group::HeadroomEnv, entry.clone(), None, cx).detach(), cx)
        })
        .collect();
    let words = "At startup the CLI reinstalls the service if values differ. Removing a name here does not unset it in the service. HEADROOM_TOOL_SEARCH defaults to 0.";
    Row::new(tr("Headroom environment", cx)).description(tr(words, cx)).child(form).children(rows).into_any_element()
}

/// A line of code with a button that takes it out of the list.
pub(super) fn removable(entry: String, label: SharedString, says: SharedString, disabled: bool, remove: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let button = Button::new(SharedString::from(format!("remove {entry}"))).variant(Variant::Ghost).size_of(Size::Sm).label(label).name(says).disabled(disabled);
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(text(div(), 400, 14., 20.).min_w_0().font(look(cx).mono.clone()).child(entry))
        .child(button.on_click(move |_, window, cx| remove(window, cx)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_takes_what_the_cli_reads() {
        assert!(valid(Kind::Limit, "unlimited") && valid(Kind::Limit, "3") && !valid(Kind::Limit, "0") && !valid(Kind::Limit, ""));
        assert!(!valid(Kind::Count, "unlimited") && valid(Kind::Count, "18446744073709551615") && !valid(Kind::Count, "18446744073709551616"));
        assert!(valid(Kind::Percent, "0") && valid(Kind::Percent, "100") && !valid(Kind::Percent, "101"));
        assert!(valid(Kind::Model, ""));
    }

    #[test]
    fn the_service_takes_only_its_own_variables() {
        assert!(variable("HEADROOM_TOOL_SEARCH"));
        assert!(["HEADROOM_", "HEADROOM_PORT", "HEADROOM_HOST", "headroom_x", "PATH"].iter().all(|name| !variable(name)));
    }
}
