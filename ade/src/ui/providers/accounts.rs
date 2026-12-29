//! Settings → Providers → Agent: the accounts Agent's threads run on, kept by its CLI in `~/.agents/accounts.json`
//! (`agent-accounts.tsx`). Subscriptions sign in with the CLI's own login; API keys are typed here and never come back.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_host::providers::{AuthAction, provider_auth_command};
use ade_host::tool_settings::{DeviceAccountEdit, account_usage, device_accounts};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, SharedString, Task, Window, div, px};
use serde::Deserialize;

use super::Account as Mode;
use super::account_limits::{bars, peak, rules, switch_percent, usage_note};
use super::device;
use super::parts::{Told, card, field, mask, put, quiet, read, small, text_in, titled, typed};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::{Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::menu::{Align, Item, Menu};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::settings::forms::{Draft, Submit};
use crate::ui::settings::layout::{Work, follow};
use crate::ui::settings::limits::{self, Group, ROUTING};
use crate::ui::terminal::sign_in;

const ACCOUNTS: &str = "device-accounts";
const USAGE: &str = "account-usage/";

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Account {
    pub provider: String,
    pub name: String,
    /// A UsageFleet pool, signed in with a device token.
    pub pool: bool,
    /// An API key, not a subscription.
    pub key: bool,
    pub server: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Login {
    pub plugin: String,
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Accounts {
    pub accounts: Vec<Account>,
    pub methods: Vec<Login>,
    /// The providers that take an API key.
    pub keys: Vec<String>,
}

/// One row of what the CLI says of its accounts' limits.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Usage {
    pub provider: String,
    pub name: String,
    /// The next thread on this provider starts here.
    pub next: bool,
    pub windows: Vec<Period>,
    /// Unix milliseconds of the last answer that carried the windows.
    pub read_at: Option<u64>,
    pub error: Option<String>,
    /// Dollars an API key spent on this device in the last 30 days.
    pub spent: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Period {
    /// "5h", "week" or "month".
    pub window: String,
    pub used: f64,
    pub resets_at: Option<u64>,
}

const NAMES: [(&str, &str); 44] = [
    ("anthropic", "Anthropic"),
    ("openai-codex", "ChatGPT (Codex)"),
    ("github-copilot", "GitHub Copilot"),
    ("xai-grok", "Grok"),
    ("usagefleet", "UsageFleet"),
    ("openrouter", "OpenRouter"),
    ("openai", "OpenAI"),
    ("groq", "Groq"),
    ("cerebras", "Cerebras"),
    ("mistral", "Mistral"),
    ("xai", "xAI"),
    ("meta", "Meta"),
    ("deepseek", "DeepSeek"),
    ("together", "Together AI"),
    ("fireworks", "Fireworks AI"),
    ("deepinfra", "DeepInfra"),
    ("novita", "Novita AI"),
    ("perplexity", "Perplexity"),
    ("huggingface", "Hugging Face"),
    ("nvidia", "NVIDIA"),
    ("baseten", "Baseten"),
    ("nebius", "Nebius"),
    ("scaleway", "Scaleway"),
    ("stackit", "STACKIT"),
    ("chutes", "Chutes"),
    ("cortecs", "Cortecs"),
    ("fpt", "FPT Cloud"),
    ("firmware", "Firmware"),
    ("302ai", "302.AI"),
    ("conifer", "Conifer"),
    ("celeris", "Celeris"),
    ("orcarouter", "OrcaRouter"),
    ("vercel-ai-gateway", "Vercel AI Gateway"),
    ("opencode", "OpenCode Zen"),
    ("opencode-go", "OpenCode Go"),
    ("moonshotai", "Moonshot AI"),
    ("moonshotai-cn", "Moonshot AI (China)"),
    ("kimi-coding", "Kimi for Coding"),
    ("zai", "Z.ai"),
    ("zai-coding-cn", "Z.ai Coding (China)"),
    ("minimax", "MiniMax"),
    ("minimax-cn", "MiniMax (China)"),
    ("alibaba-coding-plan", "Alibaba Coding Plan"),
    ("qwen-token-plan", "Qwen Token Plan"),
];
const MORE_NAMES: [(&str, &str); 2] = [("xiaomi", "Xiaomi MiMo"), ("ant-ling", "Ant Ling")];

pub fn account_provider(id: &str) -> &str {
    NAMES.iter().chain(&MORE_NAMES).find(|(known, _)| *known == id).map_or(id, |(_, name)| name)
}

/// The name in the key form: an OpenAI key can serve the models of a ChatGPT subscription or OpenAI's own list.
fn key_provider(id: &str) -> &str {
    if id == "openai-codex" { "OpenAI (Codex models)" } else { account_provider(id) }
}

/// The accounts under their providers, each provider's in the order Agent tries them: subscriptions, then API keys.
fn account_groups(accounts: &[Account]) -> Vec<(String, Vec<Account>)> {
    let mut groups: Vec<(String, Vec<Account>)> = Vec::new();
    for account in accounts.iter().filter(|account| !account.key).chain(accounts.iter().filter(|account| account.key)) {
        match groups.iter_mut().find(|(provider, _)| *provider == account.provider) {
            Some((_, rows)) => rows.push(account.clone()),
            None => groups.push((account.provider.clone(), vec![account.clone()])),
        }
    }
    groups
}

/// A name no account of `provider` has: "openai", then "openai 2".
fn free_name(accounts: &[Account], provider: &str) -> String {
    let taken: HashSet<&str> = accounts.iter().filter(|account| account.provider == provider).map(|account| account.name.as_str()).collect();
    if !taken.contains(provider) {
        return provider.into();
    }
    (2..).map(|next| format!("{provider} {next}")).find(|name| !taken.contains(name.as_str())).unwrap_or_default()
}

fn kind_of(account: &Account) -> &'static str {
    match account {
        Account { key: true, .. } => "API key",
        Account { pool: true, .. } => "UsageFleet",
        _ => "Subscription",
    }
}

/// The CLI's accounts of this device, after `change` when there is one. The key stays out of every kept answer.
pub fn change(change: Option<DeviceAccountEdit>, cx: &App) -> Task<Result<Accounts, String>> {
    host::call(move |app| async move { read(serde_json::to_value(device_accounts(app.state(), change).await?).map_err(|error| error.to_string())?) }, cx)
}

fn accounts_of(cx: &mut App) -> Held<Accounts> {
    query::query(ACCOUNTS, |app| async move { read(serde_json::to_value(device_accounts(app.state(), None).await?).map_err(|error| error.to_string())?) }, cx)
}

/// The limits of the CLI's accounts as they are now, for who only shows them.
pub fn account_usages(cx: &mut App) -> Held<Vec<Usage>> {
    query::query(format!("{USAGE}now"), |app| async move { read(serde_json::to_value(account_usage(app.state()).await?).map_err(|error| error.to_string())?) }, cx)
        .fresh_for(Duration::from_secs(60), cx)
}

/// Asks the CLI again every minute for as long as the caller is drawn.
fn each_minute(window: &mut Window, cx: &mut App) {
    window.use_keyed_state("each minute", cx, |_, cx| {
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(60)).await;
                cx.update(|cx| query::invalidate(USAGE, cx));
            }
        })
    });
}

/// `changed` hears that an account came, went or moved: Agent's status and the open thread read them again.
pub fn accounts(locked: bool, installed: bool, changed: Rc<dyn Fn(&mut App)>, window: &mut Window, cx: &mut App) -> AnyElement {
    let held = (!locked).then(|| accounts_of(cx));
    held.iter().for_each(|held| follow(held, window, cx));
    let view = held.as_ref().and_then(|held| held.data(cx).cloned());
    let limits = limits::limits(Group::Accounts, locked, window, cx);
    let list = view.as_ref().map(|view| view.accounts.clone()).unwrap_or_default();
    // The CLI says which account goes next, so it is asked again when the accounts or a rule change.
    let asked = limits.as_ref().filter(|_| !locked && installed && !list.is_empty()).map(|limits| {
        let of = ["start_on", "switch_at_percent", "switch_at", "defaults"].map(|field| limits.data[field].to_string()).join("\n");
        let names: Vec<String> = list.iter().map(|account| format!("{}/{}/{}", account.provider, account.name, account.key)).collect();
        query::query(
            format!("{USAGE}{of}\n{}", names.join("\n")),
            |app| async move { read::<Vec<Usage>>(serde_json::to_value(account_usage(app.state()).await?).map_err(|error| error.to_string())?) },
            cx,
        )
    });
    if let Some(asked) = &asked {
        follow(asked, window, cx);
        each_minute(window, cx);
    }
    // The last answer stands until the next one comes.
    let last = window.use_keyed_state("last usage", cx, |_, _| None::<Rc<Vec<Usage>>>);
    if let Some(now) = asked.as_ref().and_then(|asked| asked.data(cx).cloned()) {
        last.update(cx, |last, _| *last = Some(now));
    }
    let usage = last.read(cx).clone().filter(|_| asked.is_some());
    let unread = asked.as_ref().and_then(|asked| asked.error(cx).cloned());

    let adding = window.use_keyed_state("adding", cx, |_, _| false);
    let work = Work::of("saving", window, cx);
    let remove = window.use_keyed_state("asked", cx, |_, _| String::new());
    // "Default account for …" on this page lists the accounts too.
    let changed: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
        query::invalidate(ROUTING, cx);
        changed(cx);
    });
    let save: Save = {
        let (work, remove, changed) = (work.clone(), remove.clone(), changed.clone());
        Rc::new(move |edit, done, cx| {
            let (remove, changed) = (remove.clone(), changed.clone());
            let kept = move |next: Accounts, cx: &mut App| {
                query::set(ACCOUNTS, next, cx);
                put(&remove, String::new(), cx);
                changed(cx);
                done(cx);
            };
            Work::run(&work, |cx| change(Some(edit), cx), kept, cx);
        })
    };
    let reread: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
        query::invalidate(ACCOUNTS, cx);
        query::invalidate(USAGE, cx);
        changed(cx);
    });
    let subscribe = {
        let (forms, work, reread) = (view.as_ref().is_some_and(|view| !view.methods.is_empty()), work.clone(), reread.clone());
        move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            // A plugin's own sign-in, such as UsageFleet's, is a form of the login dialog; the rest is the CLI's panel.
            if forms {
                let reread = reread.clone();
                return device::open(Mode::Login, None, move |_, cx| reread(cx), window, cx);
            }
            let (reread, handle) = (reread.clone(), window.window_handle());
            let command = |cx: &mut App| host::blocking(|app| provider_auth_command(app.state(), app.state(), app.state(), "agent-serve".into(), String::new(), AuthAction::Login, None), cx);
            let started = move |command, cx: &mut App| {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| sign_in(command, move |_, _, cx| reread(cx), window, cx));
                });
            };
            Work::run(&work, command, started, cx);
        }
    };
    let (adds, busy) = (*adding.read(cx), work.read(cx).busy);
    let head = div()
        .flex()
        .flex_wrap()
        .min_h(px(28.))
        .items_center()
        .gap(px(8.))
        .child(titled(text(div(), 500, 14., 20.).flex_1(), "Accounts", 4))
        .child(small("subscribe", "Add subscription", Variant::Secondary).disabled(locked || !installed).on_click(subscribe))
        .child({
            let adding = adding.clone();
            small("add key", if adds { "Cancel" } else { "Add API key" }, Variant::Secondary).disabled(locked || view.is_none()).on_click(move |_, _, cx| put(&adding, !adds, cx))
        });
    let form = view.as_ref().filter(|_| adds).map(|view| window.with_id("key form", |window| key_form(view, busy, &save, &adding, window, cx)));
    let now = jiff::Timestamp::now().as_millisecond();
    let found: HashMap<(&str, &str), &Usage> = usage.iter().flat_map(|usage| usage.iter()).map(|row| ((row.provider.as_str(), row.name.as_str()), row)).collect();
    let mut groups = Vec::new();
    for (provider, rows) in account_groups(&list) {
        let name = account_provider(&provider).to_string();
        let of = Of { rows: &rows, limits: limits.as_ref(), locked, busy, now, save: &save, asked: &remove, reread: &reread };
        let drawn = window.with_id(SharedString::from(provider.clone()), |window| {
            let draw = |(at, account): (usize, &Account)| {
                let usage = found.get(&(account.provider.as_str(), account.name.as_str())).copied();
                // Each account has a line of its own to drag.
                window.with_id(SharedString::from(account.name.clone()), |window| row(at, account, usage, &of, window, cx))
            };
            rows.iter().enumerate().map(draw).collect::<Vec<_>>()
        });
        groups.push(
            div()
                .id(SharedString::from(format!("group {provider}")))
                .role(Role::Group)
                .aria_label(name.clone())
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(quiet(name, cx).px(px(2.)).pt(px(4.)))
                .child(card(drawn, cx)),
        );
    }
    let none = view.is_some() && list.is_empty() && !adds;
    let error = [work.read(cx).error.clone(), limits.as_ref().map(|limits| limits.error.clone()).unwrap_or_default(), held.as_ref().and_then(|held| held.error(cx).cloned()).unwrap_or_default()]
        .into_iter()
        .find(|error| !error.is_empty());
    let danger = look(cx).danger;
    let words = "Add as many as you like, several to a provider too. A thread moves to the next account when a bar reaches the line on it, and to an API key once no subscription is left. Antigravity’s accounts are on its own page.";
    div()
        .id("accounts")
        .role(Role::Region)
        .aria_label("Accounts")
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(head)
        .child(quiet(words, cx))
        .children(limits.as_ref().map(|limits| rules(limits, window, cx)))
        .children(form)
        .children(groups)
        .children(none.then(|| quiet("No accounts yet. Sign in with a subscription or add an API key.", cx)))
        .children(error.map(|error| quiet(error.clone(), cx).id("accounts error").role(Role::Alert).aria_label(error).text_color(danger)))
        .children(unread.map(|error| quiet(error, cx)))
        .into_any_element()
}

/// Writes one change of the accounts; what follows runs once it is kept.
type Save = Rc<dyn Fn(DeviceAccountEdit, Box<dyn FnOnce(&mut App)>, &mut App)>;

/// What every row of a provider needs.
struct Of<'a> {
    rows: &'a [Account],
    limits: Option<&'a limits::Limits>,
    locked: bool,
    busy: bool,
    now: i64,
    save: &'a Save,
    /// The account whose removal is asked about.
    asked: &'a Entity<String>,
    reread: &'a Rc<dyn Fn(&mut App)>,
}

fn row(at: usize, account: &Account, usage: Option<&Usage>, of: &Of, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = format!("{}/{}", account.provider, account.name);
    let (percent, own) = of.limits.map_or((0., false), |limits| switch_percent(&limits.data, &account.provider, &account.name));
    let beside = |to: Option<usize>| to.and_then(|to| of.rows.get(to)).is_some_and(|other| other.key == account.key);
    let (up, down) = (beside(at.checked_sub(1)), beside(Some(at + 1)));
    let next = usage.is_some_and(|usage| usage.next);
    let badge = |id: &'static str, words: &str, tone: Tone, cx: &App| Badge::new(id, tr(words, cx)).tone(tone).small();
    let badges = [
        (of.rows.len() > 1 && next).then(|| badge("next", "Next thread", Tone::Info, cx)),
        (percent > 0. && peak(usage) >= percent).then(|| badge("past", "Past its line", Tone::Warning, cx)),
        (account.key && !of.rows[0].key && !next).then(|| badge("after", "After subscriptions", Tone::Neutral, cx)),
    ];
    let note = usage.map(|usage| usage_note(usage, account.key, of.now, cx)).unwrap_or_default();
    let line = [kind_of(account).to_string(), account.server.clone(), note].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
    let names = div()
        .min_w(px(160.))
        .flex_1()
        .child(div().flex().items_center().gap(px(8.)).child(text(div(), 500, 14., 20.).min_w_0().truncate().child(account.name.clone())).children(badges.into_iter().flatten()))
        .child(quiet(line, cx));
    let fixed = of.limits.is_none_or(|limits| of.locked || limits.managed);
    let bars = usage.filter(|usage| !usage.windows.is_empty()).map(|usage| {
        let field = format!("switch_at:{id}");
        let save = move |percent: f32, cx: &mut App| limits::save_limit(Group::Accounts, field.clone(), Some(format!("{percent}")), cx).detach();
        // Twice the share of the names beside it.
        div().min_w(px(288.)).flex_grow(2.).flex_basis(px(0.)).child(bars(&account.name, usage, (percent, own), of.now, fixed, Rc::new(save), window, cx))
    });
    let actions = if *of.asked.read(cx) == id {
        let (asked, save, account) = (of.asked.clone(), of.save.clone(), account.clone());
        let remove = small("remove", format!("Remove {}", account.name), Variant::Danger).disabled(of.busy);
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(small("keep", "Keep", Variant::Ghost).on_click(move |_, _, cx| put(&asked, String::new(), cx)))
            .child(remove.on_click(move |_, _, cx| save(DeviceAccountEdit::Remove { provider: account.provider.clone(), name: account.name.clone() }, Box::new(|_| {}), cx)))
            .into_any_element()
    } else {
        menu(account, &id, (up, down, own), of, cx)
    };
    div()
        .id(SharedString::from(id.clone()))
        .data("account", id)
        .flex()
        .flex_wrap()
        .min_h(px(48.))
        .items_center()
        .gap_x(px(16.))
        .gap_y(px(4.))
        .px(px(12.))
        .py(px(8.))
        .child(names)
        .children(bars)
        .child(actions)
        .into_any_element()
}

fn menu(account: &Account, id: &str, (up, down, own): (bool, bool, bool), of: &Of, cx: &App) -> AnyElement {
    let (off, name) = (of.locked || of.busy, account.name.clone());
    let shared = of.limits.map(|limits| limits.data["switch_at_percent"].as_str().unwrap_or_default().to_string()).unwrap_or_default();
    let shared = tr_with("Use the shared {percent}%", &[("percent", &shared)], cx);
    let (account, id, save, asked, reread) = (account.clone(), id.to_string(), of.save.clone(), of.asked.clone(), of.reread.clone());
    Menu::new("actions")
        .align(Align::End)
        .disabled(off)
        .trigger(move |trigger| MenuButton { label: format!("Actions for {name}").into(), trigger, disabled: off })
        .content(move |items, _, _| {
            let moves = |up: bool| {
                let (save, account) = (save.clone(), account.clone());
                move |_: &mut Window, cx: &mut App| save(DeviceAccountEdit::Move { provider: account.provider.clone(), name: account.name.clone(), up }, Box::new(|_| {}), cx)
            };
            let (field, asked, id, reread) = (format!("switch_at:{id}"), asked.clone(), id.clone(), reread.clone());
            let mut items = items
                .items(up.then(|| Item::new("Move up").on_select(moves(true))))
                .items(down.then(|| Item::new("Move down").on_select(moves(false))))
                .items(own.then(|| Item::new(shared.clone()).on_select(move |_, cx| limits::save_limit(Group::Accounts, field.clone(), None, cx).detach())))
                .items(account.pool.then(|| {
                    Item::new("Update token").on_select(move |window, cx| {
                        let reread = reread.clone();
                        device::open(Mode::UsageFleet, None, move |_, cx| reread(cx), window, cx)
                    })
                }));
            if up || down || own || account.pool {
                items = items.separator();
            }
            items.item(Item::new("Remove…").danger().on_select(move |_, cx| put(&asked, id.clone(), cx)))
        })
        .into_any_element()
}

/// The 28 px square with three dots that opens a menu.
#[derive(IntoElement)]
struct MenuButton {
    label: SharedString,
    trigger: crate::ui::kit::menu::Trigger,
    disabled: bool,
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.trigger.focus;
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let (muted, over, back) = (look(cx).text_secondary, look(cx).foreground, look(cx).surface_muted);
        div()
            .id("open")
            .role(Role::Button)
            .aria_label(self.label)
            .aria_expanded(self.trigger.open)
            .track_focus(&focus.tab_stop(!self.disabled))
            .relative()
            .flex()
            .size(px(28.))
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .text_color(muted)
            .when(!self.disabled, |button| button.cursor_pointer().hover(move |style| style.bg(back).text_color(over)))
            .child(icon("ellipsis", 16.))
            .children(ring)
    }
}

/// A new API key of a provider, which a second save puts in place of one of the same name.
fn key_form(view: &Accounts, busy: bool, save: &Save, adding: &Entity<bool>, window: &mut Window, cx: &mut App) -> AnyElement {
    let provider = window.use_keyed_state("provider", cx, |_, _| "anthropic".to_string());
    let of = provider.read(cx).clone();
    let told = Told::of(window, cx);
    let suggested = free_name(&view.accounts, &of);
    // The name follows the provider until the user writes one, which then stays with every provider.
    let named = window.use_keyed_state("named", cx, |_, _| false);
    let name = Draft::of("name", "", "", window, cx);
    let now = text_in(&name, cx);
    let last = window.use_keyed_state("suggested", cx, |_, _| String::new());
    if *last.read(cx) != suggested && !*named.read(cx) && now == *last.read(cx) {
        let (input, next) = (name.read(cx).input.clone(), suggested.clone());
        input.update(cx, |input, cx| input.set_value(next, window, cx));
        last.update(cx, |last, _| *last = suggested);
    } else if now != *last.read(cx) && !*named.read(cx) {
        named.update(cx, |named, _| *named = true);
    }
    let key = field("key", "", "", &told, window, cx);
    mask(&key, window, cx);
    let (name_now, key_now) = (typed(&name, cx), typed(&key, cx));
    let taken = view.accounts.iter().any(|account| account.provider == of && account.name == name_now);
    let form = format!("{of}\n{name_now}");
    let confirmed = window.use_keyed_state("confirmed", cx, |_, _| None::<String>);
    let asks = confirmed.read(cx).as_ref() == Some(&form);
    let ready = !busy && !name_now.is_empty() && !key_now.is_empty();
    let submit: Rc<dyn Fn(&mut App)> = {
        let (save, adding, confirmed, of, name) = (save.clone(), adding.clone(), confirmed.clone(), of.clone(), name_now.clone());
        Rc::new(move |cx| {
            if taken && !asks {
                return put(&confirmed, Some(form.clone()), cx);
            }
            let adding = adding.clone();
            save(DeviceAccountEdit::Key { provider: of.clone(), name: name.clone(), key: key_now.clone(), replace: taken }, Box::new(move |cx| put(&adding, false, cx)), cx);
        })
    };
    for draft in [&name, &key] {
        let submit = submit.clone();
        Draft::on_submit(draft, ready.then(|| Rc::new(move |_: String, _: &mut Window, cx: &mut App| submit(cx)) as Submit), cx);
    }
    let (border, ground) = (crate::look::fade(look(cx).border, 0.6), look(cx).surface);
    let options = view.keys.iter().map(|id| Choice::new(id.clone(), key_provider(id).to_string())).collect::<Vec<_>>();
    let choose = Select::new("key provider", "API key provider", of).options(options).w(px(208.)).gap(px(4.)).px(px(8.)).on_change(move |value, _, cx| put(&provider, value.to_string(), cx));
    // A screen reader hears more than the word over it.
    let choose = div().flex().flex_col().gap(px(6.)).child(text(div(), 500, 14., 20.).child("Provider")).child(choose);
    div()
        .id("key form")
        .role(Role::Form)
        .aria_label("Add API key")
        .flex()
        .flex_col()
        .gap(px(12.))
        .rounded(radius::XL)
        .border_1()
        .border_color(border)
        .bg(ground)
        .p(px(12.))
        .child(div().flex().flex_wrap().items_end().gap(px(12.)).child(choose).child(div().min_w(px(160.)).flex_1().child(Input::new(&name.read(cx).input.clone(), "Account name").labelled())))
        .child(Input::new(&key.read(cx).input.clone(), "API key").labelled())
        .child(quiet("Kept on this device in ~/.agents/accounts.json, which only you can read. This page never shows it again.", cx))
        .children(asks.then(|| {
            let words = format!("{name_now} already exists. Save again to replace its key.");
            text(div(), 400, 12., 16.).id("replaces").role(Role::Alert).aria_label(words.clone()).child(words)
        }))
        .child(
            div()
                .flex()
                .child(small("save key", if asks { "Replace key" } else { "Save API key" }, Variant::Primary).size_of(Size::Sm).loading(busy).disabled(!ready).on_click(move |_, _, cx| submit(cx))),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(provider: &str, name: &str) -> Account {
        Account { provider: provider.into(), name: name.into(), key: true, ..Account::default() }
    }

    fn names(rows: &[Account]) -> Vec<&str> {
        rows.iter().map(|row| row.name.as_str()).collect()
    }

    #[test]
    fn a_providers_accounts_stay_together_in_the_order_agent_tries_them() {
        let groups = account_groups(&[account("openai", "work"), account("anthropic", "max"), account("openai", "home")]);
        assert_eq!(groups.iter().map(|(provider, rows)| (provider.as_str(), names(rows))).collect::<Vec<_>>(), [("openai", vec!["work", "home"]), ("anthropic", vec!["max"])]);
    }

    #[test]
    fn a_providers_keys_come_after_its_subscriptions() {
        let groups = account_groups(&[account("anthropic", "key"), Account { key: false, ..account("anthropic", "max") }]);
        assert_eq!(names(&groups[0].1), ["max", "key"]);
    }

    #[test]
    fn a_second_key_of_a_provider_gets_a_name_of_its_own() {
        assert_eq!(free_name(&[], "openai"), "openai");
        assert_eq!(free_name(&[account("openai", "openai"), account("groq", "openai 2")], "openai"), "openai 2");
        assert_eq!(free_name(&[account("openai", "openai"), account("openai", "openai 2")], "openai"), "openai 3");
    }

    #[test]
    fn a_provider_without_a_brand_name_shows_its_id() {
        assert_eq!(account_provider("openai"), "OpenAI");
        assert_eq!(account_provider("my-proxy"), "my-proxy");
    }
}
