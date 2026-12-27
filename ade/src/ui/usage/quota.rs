//! Limits other sources report: HTTP endpoints and CLIProxyAPI hubs the user adds, and the plans and reset credits of
//! Codex and Claude (`usage-quota.tsx`, `usage-hub.tsx`, `usage-credits.tsx`).

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_host::usage::quota::{self, QuotaAccount, QuotaSource};
use ade_host::usage::{UsageAccessState, UsageAgent, UsageLimitWindow, credits};
use gpui_kit::base;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FontWeight, Role, SharedString, Subscription, Task, Window, div, px, relative, rgb};
use serde::Deserialize;
use serde_json::{Value, json};

use super::access::answers;
use super::format;
use super::model::display;
use super::parts::{action, ghost, small};
use super::rows::{CardLimit, LimitRows, OpenUsage};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, page_width, radius, text};
use crate::prefs;
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputContentType, InputState};
use crate::ui::kit::{focus_ring, focus_visible, part};

const SOURCES: &str = "quota-sources";
/// What each source answered, by its id.
pub const READ: &str = "quota-read/";
const HUBS: &str = "usage-hubs";
const HUB: &str = "usage-hub-limits/";

#[derive(Clone, Debug, Deserialize)]
struct Hub {
    url: String,
    ready: bool,
}

#[derive(Debug, Deserialize)]
struct HubLimits {
    notices: Vec<String>,
    accounts: Vec<HubAccount>,
}

#[derive(Clone, Debug, Deserialize)]
struct HubAccount {
    id: String,
    provider: String,
    label: String,
    plan: Option<String>,
    windows: Vec<HubWindow>,
    reset: Option<HubReset>,
}

#[derive(Clone, Debug, Deserialize)]
struct HubWindow {
    label: String,
    used: f64,
    reset: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
struct HubReset {
    id: String,
    count: u64,
    expires: f64,
}

fn sources(cx: &mut App) -> Held<Vec<QuotaSource>> {
    query::blocking(SOURCES, |app| quota::quota_sources(app.state()), cx).fresh_for(Duration::from_secs(60), cx)
}

fn read_source(id: &str, cx: &mut App) -> Held<Vec<QuotaAccount>> {
    let of = id.to_string();
    let ask = move |app: ade_host::shell::AppHandle| {
        let of = of.clone();
        async move { quota::quota_read(app.state(), of).await }
    };
    query::query(format!("{READ}{id}"), ask, cx).fresh_for(Duration::from_secs(60), cx)
}

async fn ask_hub<T: serde::de::DeserializeOwned>(app: ade_host::shell::AppHandle, request: Value) -> Result<T, String> {
    let answer = quota::hub::usage_hub(app.state(), request).await?;
    serde_json::from_value(answer).map_err(|error| error.to_string())
}

fn hubs(cx: &mut App) -> Held<Vec<Hub>> {
    query::query(HUBS, |app| ask_hub(app, json!({"action": "list"})), cx).fresh_for(Duration::from_secs(60), cx)
}

fn read_hub(url: &str, cx: &mut App) -> Held<HubLimits> {
    let request = json!({"action": "read", "url": url});
    query::query(format!("{HUB}{url}"), move |app| ask_hub(app, request.clone()), cx).fresh_for(Duration::from_secs(60), cx)
}

/// The browser's `<meter>`: a bar half as high as its line, always in its color for a good value.
fn native_meter(name: &str, percent: f64, cx: &App) -> impl IntoElement + use<> {
    let dark = look(cx).dark;
    let (track, line, full) = if dark { (rgb(0x3b3b3b), rgb(0x545454), rgb(0x74b374)) } else { (rgb(0xefefef), rgb(0xcccccc), rgb(0x107c10)) };
    div()
        .id(SharedString::from(format!("meter {name}")))
        .role(Role::Meter)
        .aria_label(name.to_string())
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .aria_numeric_value(percent)
        .flex()
        .items_center()
        .w_full()
        .h(px(16.))
        .child(div().w_full().h(px(8.)).overflow_hidden().rounded_full().border_1().border_color(line).bg(track).child(div().h_full().rounded_full().w(relative((percent / 100.) as f32)).bg(full)))
}

/// A text a screen reader hears when it comes: `role="alert"` or `role="status"`.
fn said(id: &'static str, role: Role, line: impl Into<SharedString>) -> impl IntoElement {
    let line = line.into();
    div().id((id, role as usize)).role(role).aria_label(line.clone()).child(line)
}

/// `space-y-2`, and a line over it.
fn block(cx: &App) -> Div {
    text(div(), 400, 14., 20.).flex().flex_col().gap(px(8.)).border_t_1().border_color(look(cx).border).py(px(8.))
}

type Run = Rc<dyn Fn(&mut App) -> Task<Result<(), String>>>;

/// Spends one reset credit after a question. `run` answers what to say then, nothing for a text shown elsewhere.
struct ResetAction {
    label: String,
    run: Run,
    asking: bool,
    pending: bool,
    error: Option<String>,
}

impl ResetAction {
    fn start(&mut self, cx: &mut Context<ResetAction>) {
        self.pending = true;
        let done = (self.run.clone())(cx);
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                (this.pending, this.asking, this.error) = (false, false, done.err());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for ResetAction {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ResetAction>) -> impl IntoElement {
        let row = if self.asking {
            let question = tr_with("Spend one reset credit for {label}? This cannot be undone.", &[("label", &self.label)], cx);
            let cancel = cx.listener(|this, _, _, cx| {
                this.asking = false;
                cx.notify();
            });
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .child(question)
                .child(Button::new("confirm").size_of(Size::Sm).label(tr("Confirm reset", cx)).disabled(self.pending).on_click(cx.listener(|this, _, _, cx| this.start(cx))))
                .child(ghost("cancel", tr("Cancel", cx)).disabled(self.pending).on_click(cancel))
        } else {
            let ask = cx.listener(|this, _, _, cx| {
                (this.asking, this.error) = (true, None);
                cx.notify();
            });
            div().flex().child(action("use", tr("Use reset", cx)).disabled(self.pending).on_click(ask))
        };
        div().flex().flex_col().gap(px(4.)).child(row).children(self.error.clone().map(|error| said("failed", Role::Alert, error)))
    }
}

/// Every source on the usage page.
pub struct Quotas {
    sources: Held<Vec<QuotaSource>>,
    reads: BTreeMap<String, Held<Vec<QuotaAccount>>>,
    hubs: Held<Vec<Hub>>,
    limits: BTreeMap<String, Held<HubLimits>>,
    /// What came of a reset at a hub, by its address.
    messages: BTreeMap<String, String>,
    open: HashSet<String>,
    resets: BTreeMap<String, Entity<ResetAction>>,
    watched: Vec<Subscription>,
    _lists: [Subscription; 2],
}

impl Quotas {
    pub fn new(cx: &mut Context<Quotas>) -> Quotas {
        let (sources, hubs) = (sources(cx), hubs(cx));
        query::reopened(&sources, cx);
        query::reopened(&hubs, cx);
        let _lists = [cx.observe(&sources, |this: &mut Quotas, _, cx| this.follow(cx)), cx.observe(&hubs, |this: &mut Quotas, _, cx| this.follow(cx))];
        let mut this = Quotas { sources, reads: BTreeMap::new(), hubs, limits: BTreeMap::new(), messages: BTreeMap::new(), open: HashSet::new(), resets: BTreeMap::new(), watched: Vec::new(), _lists };
        this.follow(cx);
        this
    }

    /// Asks each source and hub on the lists, and lets go of those that left them.
    fn follow(&mut self, cx: &mut Context<Quotas>) {
        let ids: Vec<String> = self.sources.data(cx).into_iter().flat_map(|list| list.iter().map(|source| source.id.clone())).collect();
        let urls: Vec<String> = self.hubs.data(cx).into_iter().flat_map(|list| list.iter().map(|hub| hub.url.clone())).collect();
        self.reads = ids.into_iter().map(|id| (id.clone(), read_source(&id, cx))).collect();
        self.limits = urls.into_iter().map(|url| (url.clone(), read_hub(&url, cx))).collect();
        self.watched = self.reads.values().map(|held| query::watch(held, cx)).collect();
        self.watched.extend(self.limits.values().map(|held| query::watch(held, cx)));
        cx.notify();
    }

    fn hub(&mut self, hub: &Hub, window: &mut Window, cx: &mut Context<Quotas>) -> AnyElement {
        let url = hub.url.clone();
        let Some(held) = self.limits.get(&url).cloned() else { return div().into_any_element() };
        let (data, error, loading) = (held.data(cx).cloned(), held.error(cx).cloned(), held.read(cx).loading);
        let again = held.clone();
        let refresh = ghost("refresh", "Refresh hub").disabled(loading).on_click(move |_, _, cx| again.update(cx, |query, cx| query.refetch(cx)));
        let mut accounts = Vec::new();
        for account in data.iter().flat_map(|data| &data.accounts) {
            accounts.push(self.account(&url, account, window, cx));
        }
        let none = data.as_ref().is_some_and(|data| data.accounts.is_empty() && data.notices.is_empty());
        let notices = data.iter().flat_map(|data| data.notices.clone()).enumerate().map(|(at, notice)| div().id(("notice", at)).role(Role::Alert).aria_label(notice.clone()).child(notice));
        block(cx)
            .id(SharedString::from(url.clone()))
            .role(Role::Region)
            .aria_label(format!("CLIProxyAPI {url}"))
            .child(div().flex().items_center().justify_between().gap(px(8.)).child(div().min_w_0().font_weight(FontWeight::MEDIUM).child(format!("CLIProxyAPI · {url}"))).child(refresh))
            .children(self.messages.get(&url).filter(|message| !message.is_empty()).cloned().map(|message| said("message", Role::Status, message)))
            .children(error.map(|error| said("error", Role::Alert, error)))
            .when(data.is_none() && loading, |hub| hub.child(said("reading", Role::Status, "Reading hub limits…")))
            .children(notices)
            .when(none, |hub| hub.child("No active accounts."))
            .children(accounts)
            .into_any_element()
    }

    /// `<details>`: an account's name, and its windows once it is open.
    fn account(&mut self, url: &str, account: &HubAccount, window: &mut Window, cx: &mut Context<Quotas>) -> AnyElement {
        let key = format!("{url} {}", account.id);
        let open = self.open.contains(&key);
        let name = [Some(&account.provider), Some(&account.label), account.plan.as_ref().filter(|plan| !plan.is_empty())].into_iter().flatten().cloned().collect::<Vec<_>>().join(" · ");
        let id: gpui_kit::ElementId = SharedString::from(key.clone()).into();
        let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
        let summary = base::Button::new(part(&id, "summary"))
            .track_focus(&focus)
            .accessibility_label(name.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.open.remove(&key) {
                    this.open.insert(key.clone());
                }
                cx.notify();
            }))
            .child(icon(if open { "chevron-down" } else { "chevron-right" }, 12.))
            .child(name)
            .children(ring);
        let body = open.then(|| {
            let show_used = prefs::get(cx).usage_limits_show_used;
            let windows = account.windows.iter().map(|of| {
                let shown = display(of.used, show_used);
                let resets = of.reset.filter(|at| *at > 0.).map(|at| format!("Resets {}", format::date_time(at as i64, cx)));
                div().child(div().flex().justify_between().gap(px(8.)).child(of.label.clone()).child(shown.label)).child(native_meter(&of.label, shown.width, cx)).children(resets)
            });
            let windows: Vec<_> = windows.collect();
            let reset = account.reset.as_ref().map(|reset| {
                let line = format!("Reset credits · {} · Next expires {}", reset.count, format::date_time(reset.expires as i64, cx));
                div().flex().flex_col().gap(px(8.)).child(line).child(self.reset(url, account, reset, cx))
            });
            div().flex().flex_col().gap(px(8.)).when(windows.is_empty(), |body| body.child("No current windows.")).children(windows).children(reset)
        });
        div().flex().flex_col().gap(px(8.)).child(summary).children(body).into_any_element()
    }

    fn reset(&mut self, url: &str, account: &HubAccount, reset: &HubReset, cx: &mut Context<Quotas>) -> Entity<ResetAction> {
        if let Some(action) = self.resets.get(&reset.id) {
            return action.clone();
        }
        let (this, url) = (cx.weak_entity(), url.to_string());
        let request = json!({"action": "reset", "url": url, "account": account.id, "credit": reset.id, "confirmed": true});
        let run = move |cx: &mut App| {
            let (this, url, request) = (this.clone(), url.clone(), request.clone());
            let asked = host::call(|app| ask_hub::<Value>(app, request), cx);
            cx.spawn(async move |cx| {
                let answer = asked.await?;
                let said = match answer["outcome"].as_str().unwrap_or_default() {
                    "reset" => "Limits reset.",
                    "nothing_to_reset" => "No limits need resetting.",
                    "already_redeemed" => "Credit already used.",
                    "no_credit" => "No available credit.",
                    _ => "Refresh hub limits.",
                };
                let warning = if answer["warning"] == true { " The hub cooldown could not be cleared." } else { "" };
                let _ = this.update(cx, |this, cx| {
                    this.messages.insert(url.clone(), format!("{said}{warning}"));
                    if let Some(held) = this.limits.get(&url).cloned() {
                        held.update(cx, |query, cx| query.refetch(cx));
                    }
                    cx.notify();
                });
                Ok(())
            })
        };
        let label = format!("{} {}", account.provider, account.label);
        let action = cx.new(|_| ResetAction { label, run: Rc::new(run), asking: false, pending: false, error: None });
        self.resets.insert(reset.id.clone(), action.clone());
        action
    }

    fn source(&self, source: &QuotaSource, cx: &App) -> Vec<AnyElement> {
        let Some(held) = self.reads.get(&source.id) else { return Vec::new() };
        let status = |line: String| vec![small(line.clone(), cx).id(SharedString::from(source.id.clone())).role(Role::Status).aria_label(line).into_any_element()];
        if let Some(error) = held.error(cx) {
            return status(format!("{} · {error}", source.endpoint));
        }
        let Some(accounts) = held.data(cx) else { return status("Reading quota…".into()) };
        let show_used = prefs::get(cx).usage_limits_show_used;
        let quiet = look(cx).text_secondary;
        let account = |account: &QuotaAccount| {
            let windows = account.windows.iter().map(|of| {
                let shown = display(of.used_percent, show_used);
                let resets = of.resets_at.as_deref().and_then(moment).map(|at| format!("Resets {}", format::date_time(at, cx)));
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().flex().flex_wrap().justify_between().gap(px(4.)).child(of.label.clone()).child(shown.label))
                    .child(native_meter(&of.label, shown.width, cx))
                    .children(resets)
            });
            text(div(), 400, 12., 16.)
                .id(SharedString::from(format!("{} {}", source.id, account.id)))
                .role(Role::Region)
                .aria_label(account.label.clone())
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(8.))
                .py(px(4.))
                .child(div().font_weight(FontWeight::BOLD).child(account.label.clone()))
                .child(div().truncate().text_color(quiet).child(format!("{} {}", source.endpoint, account.provider_instance_id.as_deref().unwrap_or_default())))
                .children(windows)
                .into_any_element()
        };
        accounts.iter().map(account).collect()
    }
}

/// A date as `Date.parse` reads it, in milliseconds.
fn moment(date: &str) -> Option<i64> {
    let at = date.parse::<jiff::Timestamp>().ok().or_else(|| Some(date.parse::<jiff::civil::Date>().ok()?.to_zoned(jiff::tz::TimeZone::UTC).ok()?.timestamp()));
    at.map(|at| at.as_millisecond())
}

impl Render for Quotas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Quotas>) -> impl IntoElement {
        let mut rows = Vec::new();
        for hub in self.hubs.data(cx).cloned().iter().flat_map(|list| list.iter()) {
            rows.push(self.hub(hub, window, cx));
        }
        for source in self.sources.data(cx).cloned().iter().flat_map(|list| list.iter()) {
            rows.extend(self.source(source, cx));
        }
        // The page's own gap, between things the web has as children of the page.
        div().flex().flex_col().gap(px(24.)).children(rows)
    }
}

impl Quotas {
    pub fn is_empty(&self, cx: &App) -> bool {
        self.hubs.data(cx).is_none_or(|list| list.is_empty()) && self.sources.data(cx).is_none_or(|list| list.is_empty())
    }
}

/// The rows of the account `instance` at every source, as the thread details card draws them.
pub struct ThreadQuota {
    quotas: Entity<Quotas>,
    instance: String,
    open_usage: Option<OpenUsage>,
    _quotas: Subscription,
}

impl ThreadQuota {
    pub fn new(instance: String, open_usage: Option<OpenUsage>, cx: &mut Context<ThreadQuota>) -> ThreadQuota {
        let quotas = cx.new(Quotas::new);
        let _quotas = cx.observe(&quotas, |_, _, cx| cx.notify());
        ThreadQuota { quotas, instance, open_usage, _quotas }
    }
}

fn card(window: &quota::QuotaWindow) -> CardLimit {
    let length = match window.kind.as_str() {
        "session" => "5h",
        "weekly" => "7d",
        _ => "",
    };
    let resets_at = window.resets_at.as_deref().and_then(moment).map_or(0, |at| (at / 1000).max(0) as u64);
    CardLimit {
        id: window.id.clone(),
        label: window.label.clone(),
        weekly: window.kind == "weekly",
        scoped: false,
        window: UsageLimitWindow { window: length.into(), used: window.used_percent, resets_at },
    }
}

impl Render for ThreadQuota {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ThreadQuota>) -> impl IntoElement {
        let quotas = self.quotas.read(cx);
        let accounts = quotas.reads.iter().filter(|(_, held)| held.error(cx).is_none()).flat_map(|(source, held)| {
            let accounts = held.data(cx).into_iter().flat_map(|accounts| accounts.iter()).filter(|account| account.provider_instance_id.as_ref() == Some(&self.instance));
            accounts.map(move |account| (source, account))
        });
        let rows: Vec<_> = accounts
            .map(|(source, account)| LimitRows {
                id: format!("{source} {}", account.id).into(),
                account: Some(account.label.clone()),
                limits: account.windows.iter().map(card).collect(),
                open_usage: self.open_usage.clone(),
            })
            .collect();
        div().flex().flex_col().children(rows)
    }
}

/// A form of an address and a secret. The secret leaves its field the moment it is sent.
struct SourceForm {
    url: Entity<InputState>,
    secret: Entity<InputState>,
    /// The address of a source that is known already.
    fixed: bool,
    _fields: [Subscription; 2],
}

/// The HTTP sources and the hubs, on the settings page of the providers.
pub struct UsageProviders {
    sources: Held<Vec<QuotaSource>>,
    hubs: Held<Vec<Hub>>,
    source: Option<SourceForm>,
    hub: Option<SourceForm>,
    changing: bool,
    error: Option<String>,
    changing_hub: bool,
    hub_error: Option<String>,
    _lists: [Subscription; 2],
}

impl UsageProviders {
    pub fn new(cx: &mut Context<UsageProviders>) -> UsageProviders {
        let (sources, hubs) = (sources(cx), hubs(cx));
        let _lists = [query::watch(&sources, cx), query::watch(&hubs, cx)];
        UsageProviders { sources, hubs, source: None, hub: None, changing: false, error: None, changing_hub: false, hub_error: None, _lists }
    }

    fn form(
        &self,
        url: String,
        fixed: bool,
        placeholder: &'static str,
        submit: fn(&mut UsageProviders, &mut Window, &mut Context<UsageProviders>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SourceForm {
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(url));
        let secret = cx.new(|cx| InputState::new(window, cx).masked(true));
        let mut listen = |field: &Entity<InputState>| {
            cx.subscribe_in(field, window, move |this: &mut UsageProviders, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => submit(this, window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            })
        };
        let _fields = [listen(&address), listen(&secret)];
        let first = if fixed { &secret } else { &address };
        first.update(cx, |field, cx| field.focus(window, cx));
        SourceForm { url: address, secret, fixed, _fields }
    }

    fn change(&mut self, remove: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.changing {
            return;
        }
        let (mut url, mut bearer) = (None, None);
        if let Some(form) = self.source.as_ref() {
            let secret = form.secret.read(cx).value().to_string();
            form.secret.update(cx, |field, cx| field.set_value("", window, cx));
            if remove.is_none() {
                url = Some(form.url.read(cx).value().trim().to_string());
                bearer = Some(secret).filter(|secret| !secret.is_empty());
            }
        }
        if remove.is_none() && url.as_ref().is_none_or(String::is_empty) {
            return;
        }
        self.changing = true;
        let changed = host::blocking(move |app| quota::quota_change(app.state(), remove, url, bearer), cx);
        cx.spawn(async move |this, cx| {
            let changed = changed.await;
            let _ = this.update(cx, |this, cx| {
                this.changing = false;
                match changed {
                    Ok(list) => {
                        query::set(SOURCES, list, cx);
                        query::invalidate(READ, cx);
                        (this.source, this.error) = (None, None);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change_hub(&mut self, remove: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.changing_hub {
            return;
        }
        let request = match (remove, self.hub.as_ref()) {
            (Some(url), _) => json!({"action": "remove", "url": url}),
            (None, Some(form)) => {
                let (url, key) = (form.url.read(cx).value().trim().to_string(), form.secret.read(cx).value().to_string());
                if url.is_empty() || key.is_empty() {
                    return;
                }
                form.secret.update(cx, |field, cx| field.set_value("", window, cx));
                json!({"action": "save", "url": url, "key": key})
            }
            (None, None) => return,
        };
        (self.changing_hub, self.hub_error) = (true, None);
        let changed = host::call(|app| ask_hub::<Vec<Hub>>(app, request), cx);
        cx.spawn(async move |this, cx| {
            let changed = changed.await;
            let _ = this.update(cx, |this, cx| {
                this.changing_hub = false;
                match changed {
                    Ok(list) => {
                        query::set(HUBS, list, cx);
                        query::invalidate(HUB, cx);
                        this.hub = None;
                    }
                    Err(error) => this.hub_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_source(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.source = Some(self.form(url, false, "https://example.com/quota", |this, window, cx| this.change(None, window, cx), window, cx));
        cx.notify();
    }

    fn open_hub(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.hub_error = None;
        let fixed = !url.is_empty();
        self.hub = Some(self.form(url, fixed, "", |this, window, cx| this.change_hub(None, window, cx), window, cx));
        cx.notify();
    }

    fn hubs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = self.hub.is_some() || self.changing_hub;
        let list = self.hubs.data(cx).cloned();
        let rows: Vec<_> = list
            .iter()
            .flat_map(|list| list.iter())
            .enumerate()
            .map(|(at, hub)| {
                let (edit, remove) = (hub.url.clone(), hub.url.clone());
                let edit = cx.listener(move |this, _, window, cx| this.open_hub(edit.clone(), window, cx));
                let gone = cx.listener(move |this, _, window, cx| this.change_hub(Some(remove.clone()), window, cx));
                div()
                    .id(("hub", at))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(hub.url.clone()))
                    .child(ghost("key", if hub.ready { "Update key" } else { "Enter key" }).disabled(busy).on_click(edit))
                    .child(ghost("remove", "Remove").name(format!("Remove hub {}", hub.url)).disabled(busy).on_click(gone))
            })
            .collect();
        let form = self.hub.as_ref().map(|form| {
            let empty = form.url.read(cx).value().trim().is_empty();
            let cancel = cx.listener(|this, _, _, cx| {
                (this.hub, this.hub_error) = (None, None);
                cx.notify();
            });
            let about = "This device · CLIProxyAPI supplies Codex, Claude and Grok limits. Only use a trusted hub. Agent remembers the management key until you quit.";
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(small(about, cx))
                .child(Input::new(&form.url, "Hub URL").muted(look(cx).text_secondary).labelled().content(InputContentType::Url).disabled(form.fixed || self.changing_hub))
                .child(Input::new(&form.secret, "Management key").muted(look(cx).text_secondary).labelled().content(InputContentType::Password).disabled(self.changing_hub))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(Button::new("save-hub").label("Save hub").disabled(empty || self.changing_hub).on_click(cx.listener(|this, _, window, cx| this.change_hub(None, window, cx))))
                        .child(Button::new("cancel-hub").variant(Variant::Ghost).label(tr("Cancel", cx)).disabled(self.changing_hub).on_click(cancel)),
                )
        });
        let error = self.hub_error.clone().or_else(|| self.hubs.error(cx).map(|error| error.to_string()));
        let add = action("add-hub", "Add hub").disabled(busy).on_click(cx.listener(|this, _, window, cx| this.open_hub(String::new(), window, cx)));
        div()
            .id("hubs")
            .role(Role::Region)
            .aria_label("CLIProxyAPI")
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(8.))
            .border_t_1()
            .border_color(look(cx).border)
            .child(div().flex().items_center().justify_between().gap(px(8.)).child("CLIProxyAPI").child(add))
            .children(rows)
            .children(form)
            .children(error.map(|error| said("hub-error", Role::Alert, error)))
    }
}

impl Render for UsageProviders {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.sources.data(cx).cloned();
        let rows: Vec<_> = list
            .iter()
            .flat_map(|list| list.iter())
            .enumerate()
            .map(|(at, source)| {
                let (endpoint, id) = (source.endpoint.clone(), source.id.clone());
                let update = source.authenticated.then(|| {
                    let edit = cx.listener(move |this, _, window, cx| this.open_source(endpoint.clone(), window, cx));
                    ghost("token", "Update token").disabled(self.changing).on_click(edit)
                });
                let gone = cx.listener(move |this, _, window, cx| this.change(Some(id.clone()), window, cx));
                let address = div().id("endpoint").flex_1().min_w_0().truncate().child(source.endpoint.clone());
                div()
                    .id(("source", at))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(crate::ui::kit::tooltip::Tooltip::text(source.endpoint.clone()).break_all().on(address))
                    .children(update)
                    .child(ghost("remove", "Remove").name(format!("Remove {}", source.endpoint)).disabled(self.changing).on_click(gone))
            })
            .collect();
        let form = self.source.as_ref().map(|form| {
            let empty = form.url.read(cx).value().trim().is_empty();
            let cancel = cx.listener(|this, _, _, cx| {
                (this.source, this.error) = (None, None);
                cx.notify();
            });
            let about = "Only enter an endpoint you trust. Opening limits requests its quota. Tokens stay in memory until you quit. Saving the same URL replaces its token.";
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .rounded(radius::LG)
                .border_1()
                .border_color(look(cx).border)
                .child(Input::new(&form.url, "Quota endpoint").muted(look(cx).text_secondary).labelled().content(InputContentType::Url))
                .child(Input::new(&form.secret, "Bearer token (optional)").muted(look(cx).text_secondary).labelled().content(InputContentType::Password))
                .child(small(about, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.changing).on_click(cancel))
                        .child(Button::new("save").label("Save source").disabled(self.changing || empty).on_click(cx.listener(|this, _, window, cx| this.change(None, window, cx)))),
                )
        });
        let failed = self.sources.error(cx).map(|_| "Could not read usage providers.".to_string());
        let add = action("add-source", "Add HTTP source").disabled(self.changing || self.source.is_some());
        let add = add.on_click(cx.listener(|this, _, window, cx| this.open_source(String::new(), window, cx)));
        text(div(), 400, 14., 20.)
            .id("usage-providers")
            .role(Role::Region)
            .aria_label("Usage providers")
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(if page_width(window, cx) >= 640. { 16. } else { 12. }))
            .child(div().flex().items_center().justify_between().gap(px(8.)).child(div().font_weight(FontWeight::MEDIUM).child("Usage providers")).child(add))
            .children(rows)
            .children(form)
            .child(self.hubs(cx))
            .children(self.error.clone().or(failed).map(|error| said("source-error", Role::Alert, error)))
    }
}

// Plans and reset credits.

#[derive(Clone, Debug, Deserialize)]
struct Credits {
    account: String,
    plan: Option<String>,
    count: u64,
    ticket: Option<String>,
    expires: Option<f64>,
    kind: Option<String>,
    session: Option<f64>,
    week: Option<f64>,
}

fn ask_credits(request: Value, cx: &App) -> Task<Result<Value, String>> {
    host::call(|app| async move { credits::usage_credits(app.state(), request).await }, cx)
}

fn outcome(status: &str) -> &'static str {
    match status {
        "reset" => "Limits reset. Read the plan again to see the new balance.",
        "nothingToReset" | "not_limited" => "No limit needs resetting.",
        "alreadyRedeemed" | "already_used" => "The reset was already used.",
        "cooldown" => "Wait before using another reset.",
        _ => "No reset is available for this account.",
    }
}

/// One account's plan, read when the user asks.
struct Plan {
    provider: &'static str,
    account: String,
    title: String,
    data: Option<Credits>,
    reset: Option<Entity<ResetAction>>,
    pending: bool,
    message: Option<SharedString>,
}

impl Plan {
    fn new(provider: &'static str, account: String) -> Plan {
        let title = if provider == "claude" { "Claude".to_string() } else { ["Codex", account.as_str()].into_iter().filter(|name| !name.is_empty()).collect::<Vec<_>>().join(" · ") };
        Plan { provider, account, title, data: None, reset: None, pending: false, message: None }
    }

    fn read(&mut self, cx: &mut Context<Plan>) {
        (self.pending, self.data, self.reset, self.message) = (true, None, None, None);
        let answer = ask_credits(json!({"account": self.account, "provider": self.provider, "consent": true, "action": "read"}), cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await.and_then(|answer| serde_json::from_value::<Credits>(answer).map_err(|error| error.to_string()));
            let _ = this.update(cx, |this, cx| {
                this.pending = false;
                match answer {
                    Ok(credits) => {
                        this.reset = credits.ticket.clone().map(|ticket| this.action(&credits.account, ticket, cx));
                        this.data = Some(credits);
                    }
                    Err(error) => this.message = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn action(&self, account: &str, ticket: String, cx: &mut Context<Plan>) -> Entity<ResetAction> {
        let this = cx.weak_entity();
        let request = json!({"account": self.account, "provider": self.provider, "consent": true, "action": "reset", "confirmed": true, "ticket": ticket});
        let run = move |cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                (this.pending, this.message) = (true, None);
                cx.notify();
            });
            let (this, answer) = (this.clone(), ask_credits(request.clone(), cx));
            cx.spawn(async move |cx| {
                let answer = answer.await;
                let _ = this.update(cx, |this, cx| {
                    let said = match answer {
                        Ok(answer) => tr(outcome(answer["status"].as_str().unwrap_or_default()), cx),
                        Err(error) => error.into(),
                    };
                    (this.pending, this.message, this.data, this.reset) = (false, Some(said), None, None);
                    cx.notify();
                });
                Ok(())
            })
        };
        let label = format!("{} · {account}", self.title);
        cx.new(|_| ResetAction { label, run: Rc::new(run), asking: false, pending: false, error: None })
    }
}

impl Render for Plan {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Plan>) -> impl IntoElement {
        let read = action("read", tr_with("Read {provider} plan", &[("provider", &self.title)], cx)).disabled(self.pending).on_click(cx.listener(|this, _, _, cx| this.read(cx)));
        let data = self.data.as_ref().map(|data| {
            let name = [Some(&self.title), Some(&data.account), data.plan.as_ref(), data.kind.as_ref()].into_iter().flatten().filter(|part| !part.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
            let used = [("Session used {used}%", data.session), ("Week used {used}%", data.week)];
            let mut facts: Vec<SharedString> = used.into_iter().filter_map(|(message, used)| Some(tr_with(message, &[("used", &used?)], cx))).collect();
            facts.push(tr_with("Reset credits available — {count}", &[("count", &data.count)], cx));
            facts.extend(data.expires.filter(|at| *at > 0.).map(|at| tr_with("Expires {date}", &[("date", &format::date_time(at as i64, cx))], cx)));
            div().flex().flex_col().gap(px(4.)).child(name).child(facts.join(" · ")).children(self.reset.clone())
        });
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().flex().child(read))
            .when(self.pending, |plan| plan.child(said("contacting", Role::Status, tr("Contacting provider…", cx))))
            .children(self.message.clone().map(|message| said("message", Role::Status, message)))
            .children(data)
    }
}

#[derive(Debug, Deserialize)]
struct Listed {
    codex: Vec<String>,
    claude: bool,
    configured: bool,
}

/// The plans and reset credits of the accounts whose usage may be read.
pub struct UsageCredits {
    access: Held<ade_host::usage::UsageAccess>,
    listed: Option<(Vec<UsageAgent>, Held<Listed>, Subscription)>,
    plans: BTreeMap<(&'static str, String), Entity<Plan>>,
    organization: Entity<InputState>,
    token: Entity<InputState>,
    pending: bool,
    error: Option<String>,
    _access: Subscription,
}

impl UsageCredits {
    pub fn new(window: &mut Window, cx: &mut Context<UsageCredits>) -> UsageCredits {
        let access = answers(cx);
        let _access = cx.observe(&access, |this: &mut UsageCredits, _, cx| this.follow(cx));
        let organization = cx.new(|cx| InputState::new(window, cx));
        let token = cx.new(|cx| InputState::new(window, cx).masked(true));
        let mut this = UsageCredits { access, listed: None, plans: BTreeMap::new(), organization, token, pending: false, error: None, _access };
        this.follow(cx);
        this
    }

    fn follow(&mut self, cx: &mut Context<UsageCredits>) {
        let access = self.access.data(cx).cloned().filter(|access| !access.locked);
        let allowed: Vec<UsageAgent> = access.iter().flat_map(|access| access.agents.iter()).filter(|agent| agent.state == UsageAccessState::Allowed).map(|agent| agent.agent).collect();
        if allowed.is_empty() {
            self.listed = None;
        } else if self.listed.as_ref().is_none_or(|(of, ..)| *of != allowed) {
            let key = format!("usage-credits/{allowed:?}");
            let ask = |app: ade_host::shell::AppHandle| async move {
                let answer = credits::usage_credits(app.state(), json!({"action": "list"})).await?;
                serde_json::from_value(answer).map_err(|error| error.to_string())
            };
            let held = query::query(key, ask, cx);
            let watch = query::watch(&held, cx);
            self.listed = Some((allowed, held, watch));
        }
        cx.notify();
    }

    fn listed(&self, cx: &App) -> Option<(Vec<UsageAgent>, Rc<Listed>)> {
        let (allowed, held, _) = self.listed.as_ref()?;
        let listed = held.data(cx)?.clone();
        (!listed.codex.is_empty() || listed.claude).then(|| (allowed.clone(), listed))
    }

    pub fn is_empty(&self, cx: &App) -> bool {
        self.listed(cx).is_none()
    }

    fn plan(&mut self, provider: &'static str, account: String, cx: &mut Context<UsageCredits>) -> Entity<Plan> {
        self.plans.entry((provider, account.clone())).or_insert_with(|| cx.new(|_| Plan::new(provider, account))).clone()
    }

    fn configure(&mut self, ready: bool, window: &mut Window, cx: &mut Context<UsageCredits>) {
        let request = if ready {
            json!({"provider": "claude", "action": "forget"})
        } else {
            let token = self.token.read(cx).value().to_string();
            self.token.update(cx, |field, cx| field.set_value("", window, cx));
            json!({"provider": "claude", "action": "configure", "consent": true, "organization": self.organization.read(cx).value().trim(), "token": token})
        };
        (self.pending, self.error) = (true, None);
        let answer = ask_credits(request, cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                (this.pending, this.error) = (false, answer.err());
                if this.error.is_none() {
                    this.plans.remove(&("claude", String::new()));
                    if let Some((_, held, _)) = &this.listed {
                        held.update(cx, |query, cx| query.refetch(cx));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn claude(&mut self, ready: bool, cx: &mut Context<UsageCredits>) -> impl IntoElement + use<> {
        let about = "Claude access lasts until you remove it, revoke usage access or quit the app. Reset credits are unavailable for macOS Keychain logins.";
        let organization = Input::new(&self.organization, tr("Claude organization ID", cx)).muted(look(cx).text_secondary).labelled().disabled(self.pending);
        let token = Input::new(&self.token, tr("Claude usage token", cx)).muted(look(cx).text_secondary).labelled().content(InputContentType::Password).disabled(self.pending);
        let label = tr(if ready { "Remove Claude access" } else { "Allow Claude for this session" }, cx);
        let press = action("claude-access", label).disabled(self.pending).on_click(cx.listener(move |this, _, window, cx| this.configure(ready, window, cx)));
        let plan = ready.then(|| self.plan("claude", String::new(), cx));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(tr(about, cx))
            .when(!ready, |form| form.child(organization).child(token))
            .child(div().flex().child(press))
            .children(self.error.clone().map(|error| said("claude-error", Role::Alert, error)))
            .children(plan)
    }
}

impl Render for UsageCredits {
    fn render(&mut self, _: &mut Window, cx: &mut Context<UsageCredits>) -> impl IntoElement {
        let Some((allowed, listed)) = self.listed(cx) else { return div().into_any_element() };
        let codex = if allowed.contains(&UsageAgent::Codex) { listed.codex.clone() } else { Default::default() };
        let codex: Vec<_> = codex.into_iter().enumerate().map(|(at, name)| div().id(("codex", at)).child(self.plan("codex", name, cx))).collect();
        let claude = (allowed.contains(&UsageAgent::Claude) && listed.claude).then(|| self.claude(listed.configured, cx));
        let title = tr("Plan and reset credits", cx);
        block(cx)
            .id("credits")
            .role(Role::Region)
            .aria_label(title.clone())
            .child(div().font_weight(FontWeight::MEDIUM).child(title))
            .child(tr("Reading a plan contacts the provider for account limits and credits. Using a reset requires separate confirmation.", cx))
            .children(codex)
            .children(claude)
            .into_any_element()
    }
}
