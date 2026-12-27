//! One provider of the page: its status, sign-in, accounts, models, limits, variables and diagnostics
//! (`provider-detail.tsx`). What belongs to one agent alone stands between its accounts and its models.

use ade_core::event::PluginStatus;
use ade_host::ipc::plugin_status::session_plugin_status;
use ade_host::ipc::{SessionAction, SessionReply, session_action};
use ade_host::providers::{AuthAction, AuthState, EnvVar, Model, ModelSource, ProviderChange, ProviderEntry, ProviderStatus, RunPath};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Context, Div, Entity, Hsla, Role, SharedString, Window, div, px};
use std::rc::Rc;
use std::time::Duration;

use super::bars::bars;
use super::model::{
    SessionLink, Tone, VIRTUAL_FROM, account_label, auth_text, brand_of, cli_accounts, cli_models, diagnostics, efforts_text, format_checked, health, method_label, model_source, row_status, run_path,
    source_label,
};
use super::page::Providers;
use super::parts::{Part, card, code, long_list, put, quiet, small, titled};
use super::secrets;
use crate::look::{Look, fade, look, mono_family, radius, text};
use crate::ui::diagnostics::parts::Copied;
use crate::ui::icons::{brand, icon};
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::settings::forms::Draft;
use crate::ui::settings::layout::{Work, follow, press};
use crate::{host, query};

/// The first word of an agent of the ACP Registry.
pub const REGISTRY: &str = "ade-acp-registry";

pub fn color_of(tone: Tone, look: &Look) -> Hsla {
    match tone {
        Tone::Neutral => look.text_secondary,
        Tone::Success => look.success,
        Tone::Info => look.info,
        Tone::Warning => look.warning,
        Tone::Danger => look.danger,
    }
}

/// The provider's brand mark, or its initial where ADE has none.
pub fn mark(entry: &ProviderEntry, size: f32, cx: &App) -> AnyElement {
    if let Some(name) = brand_of(&entry.id) {
        return brand(name, size).into_any_element();
    }
    let accent = u32::from_str_radix(entry.accent.strip_prefix('#').unwrap_or_default(), 16).ok().map(|color| Hsla::from(gpui_kit::rgb(color)));
    let initial: String = entry.name.chars().take(1).flat_map(char::to_uppercase).collect();
    text(div(), 600, 10., 10.)
        .id("mark")
        .data("accent", &entry.accent)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(radius::MD)
        .bg(fade(look(cx).foreground, 0.1))
        .when_some(accent, |mark, accent| mark.text_color(accent).border_1().border_color(accent))
        .child(initial)
        .into_any_element()
}

fn runnable(entry: &ProviderEntry) -> bool {
    entry.enabled && entry.path.is_some()
}

/// A button that puts `words` on the clipboard and says so.
fn copy(id: &'static str, label: &'static str, words: String, window: &mut Window, cx: &mut App) -> Button {
    let copied = window.use_keyed_state(id, cx, |_, _| Copied::default());
    let now = copied.read(cx).now;
    small((id, 0usize), if now { "Copied" } else { label }, Variant::Ghost).on_click(move |_, _, cx| copied.update(cx, |copied, cx| copied.copy(words.clone(), Duration::from_secs(3600), cx)))
}

pub struct Shown {
    pub entry: ProviderEntry,
    /// The account the status is of; empty is the agent's own login.
    pub account: String,
    pub status: Option<Rc<ProviderStatus>>,
    pub checking: bool,
    /// Why the last check of the account failed; empty when it did not.
    pub failure: String,
    pub providers_locked: bool,
    pub agents_locked: bool,
    pub session: Option<SessionLink>,
}

impl Providers {
    /// `own` is what belongs to this agent alone.
    pub(super) fn detail(&self, shown: &Shown, own: Vec<AnyElement>, window: &mut Window, cx: &mut Context<Providers>) -> AnyElement {
        let Shown { entry, status, session, .. } = shown;
        let status = status.as_deref();
        let inset = if window.viewport_size().width >= px(640.) { 16. } else { 12. };
        let registry = entry.command.first().is_some_and(|word| word == REGISTRY);
        let installs = (entry.path.is_none() && entry.id != "antigravity").then(|| self.install(shown, window, cx));
        let signs = !matches!(entry.id.as_str(), "antigravity" | "agent-serve") && (entry.can_login || entry.can_logout);
        let limits = status.and_then(|status| status.limits.as_ref()).filter(|limits| !limits.windows.is_empty() || !limits.credits.is_empty()).map(|limits| {
            let part = Part::new("Limits");
            let part = if limits.reached { part.about("A limit is reached: turns fail until its window resets.") } else { part };
            let bars = bars(limits, self.now, window, cx);
            part.child(bars).build(cx)
        });
        let removes = (entry.custom && !registry).then(|| {
            let name = entry.id.strip_prefix("custom:").unwrap_or(&entry.id).to_string();
            let remove = small("remove provider", format!("Remove {}", entry.name), Variant::Danger)
                .disabled(shown.providers_locked)
                .on_click(cx.listener(move |page, _, _, cx| page.change(ProviderChange::RemoveCustom { name: name.clone() }, cx)));
            Part::new("Remove").about("Takes the command off this list. Sessions that ran it keep their history.").child(div().flex().child(remove)).build(cx)
        });
        let mut parts = vec![self.head(shown, cx), about(entry, cx)];
        parts.extend(installs);
        parts.extend(signs.then(|| self.sign_in(shown, cx)));
        parts.extend(entry.accounts_supported.then(|| self.accounts(shown, window, cx)));
        parts.extend(own);
        parts.push(if entry.models == ModelSource::AgentCli { window.with_id("agent-cli", |window| agent_cli(session.as_ref(), window, cx)) } else { self.models(shown, window, cx) });
        parts.extend(limits);
        if !entry.custom || (entry.run == RunPath::Acp && !registry) {
            parts.push(self.variables(shown, window, cx));
        }
        parts.push(steps(entry, status, window, cx));
        parts.extend(removes);
        div().flex().flex_col().min_w_0().gap(px(24.)).px(px(inset)).py(px(16.)).children(parts).into_any_element()
    }

    fn head(&self, shown: &Shown, cx: &mut Context<Providers>) -> AnyElement {
        let Shown { entry, account, status, .. } = shown;
        let status = status.as_deref();
        let (line, state) = row_status(entry, status, &shown.failure);
        let (label, tone) = health(state);
        let version = status.map(|status| status.version.clone()).filter(|version| !version.is_empty()).map(|version| quiet(version, cx).max_w(px(160.)).truncate());
        let names = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(titled(text(div(), 400, 16., 24.).min_w_0().truncate(), entry.name.clone(), 3))
            .child(Badge::new("health", label).tone(tone).small())
            .children(version);
        let (id, account) = (entry.id.clone(), account.clone());
        let refresh = Button::new("refresh")
            .variant(Variant::Ghost)
            .size_of(crate::ui::kit::button::Size::Sm)
            .icon("refresh-cw", 16.)
            .label("Refresh provider status")
            .gap(px(6.))
            .loading(shown.checking)
            .disabled(!runnable(entry))
            .on_click(cx.listener(move |page, _, _, cx| page.check(&id, &account, false, cx)));
        div()
            .flex()
            .items_start()
            .gap(px(12.))
            .child(div().mt(px(2.)).child(mark(entry, 24., cx)))
            .child(div().min_w_0().flex_1().child(names).child(text(div(), 400, 14., 20.).mt(px(2.)).text_color(color_of(tone, look(cx))).child(line)))
            .child(div().flex().flex_col().flex_none().items_end().gap(px(2.)).child(refresh).children(status.map(|status| quiet(format_checked(status.checked_at, self.now), cx))))
            .into_any_element()
    }

    fn install(&self, shown: &Shown, window: &mut Window, cx: &mut Context<Providers>) -> AnyElement {
        let entry = &shown.entry;
        let words = if entry.id == "cursor" {
            "Install the pinned SDK in Agent’s private directory. Node.js 22.13+ and npm must be on PATH.".to_string()
        } else {
            format!("{} is in no folder of PATH. Install it, then refresh.", entry.program)
        };
        let off = shown.agents_locked || shown.providers_locked || !entry.enabled || self.busy;
        let npm = matches!(entry.id.as_str(), "cursor" | "codex" | "claudeAgent")
            .then(|| small("install", "Install with npm", Variant::Primary).disabled(off).on_click(cx.listener(|page, _, window, cx| page.install_agent(window, cx))));
        let copies = copy("copy install", "Copy", entry.install.clone(), window, cx);
        let row = div().flex().items_center().gap(px(8.)).px(px(12.)).py(px(8.)).child(code(entry.install.clone(), cx).min_w_0().flex_1()).children(npm).child(copies);
        Part::new("Install").about(words).child(card(vec![row.into_any_element()], cx)).build(cx)
    }

    fn sign_in(&self, shown: &Shown, cx: &mut Context<Providers>) -> AnyElement {
        let Shown { entry, account, status, .. } = shown;
        let auth = status.as_ref().map(|status| &status.auth);
        let off = !runnable(entry) || self.busy;
        // The ChatGPT connection signs in by itself.
        let keys = entry.id == "codex" && !self.chatgpt(account, cx).is_some_and(|now| now.active);
        let has_key = entry.env.iter().any(|variable| variable.name == "OPENAI_API_KEY" && matches!(variable.source.as_str(), "keychain" | "1password"));
        let title = if entry.accounts_supported { format!("Sign-in · {}", account_label(account)) } else { "Sign-in".into() };
        let page = cx.weak_entity();
        let go = |action: AuthAction, method: Option<String>| {
            let page = page.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.auth(action, method.clone(), window, cx));
            }
        };
        let mut buttons = Vec::new();
        if entry.can_login {
            buttons.push(small("login", "Sign in", Variant::Secondary).disabled(off).on_click(go(AuthAction::Login, None)));
        }
        for (at, method) in entry.login_methods.iter().enumerate() {
            buttons.push(small(("method", at), method_label(method), Variant::Ghost).disabled(off).on_click(go(AuthAction::Login, Some(method.clone()))));
        }
        if keys {
            buttons.push(small("key", "Sign in with API key", Variant::Ghost).loading(self.busy).disabled(off || !has_key).on_click(cx.listener(|page, _, _, cx| page.key_login(cx))));
        }
        if entry.can_logout {
            buttons.push(small("logout", "Sign out", Variant::Ghost).disabled(off).on_click(go(AuthAction::Logout, None)));
        }
        let mut part = Part::new(title).about(auth_text(auth)).child(div().flex().flex_wrap().gap(px(8.)).children(buttons));
        if keys && !has_key {
            part = part.child(quiet("For API key sign-in, add an OPENAI_API_KEY reference to Keychain or 1Password in Variables.", cx));
        }
        if entry.id == "claudeAgent" && auth.is_some_and(|auth| auth.state == AuthState::SignedOut) {
            part = part.child(quiet("Choose Claude.ai or the Anthropic Console to try again, or run claude auth login in a terminal and refresh the status.", cx));
        }
        if entry.can_login && !entry.can_logout {
            part = part.child(quiet("The CLI has no sign-out command: it signs out on its own screen.", cx));
        }
        part.build(cx)
    }

    fn accounts(&self, shown: &Shown, window: &mut Window, cx: &mut Context<Providers>) -> AnyElement {
        let Shown { entry, agents_locked: locked, .. } = shown;
        let words = if entry.id == "antigravity" {
            "Each account keeps its own login in a folder of its own. Threads use the default first and move down this list when a plan runs out."
        } else {
            "Each account keeps its own login in a folder of its own. New sessions start on the default; when a limit is reached, a session moves down this list."
        };
        let names = std::iter::once(String::new()).chain(entry.accounts.iter().cloned());
        let rows = names.enumerate().map(|(at, name)| self.account(at, name, shown, window, cx)).collect::<Vec<_>>();
        let draft = Draft::of("new account", "", "", window, cx);
        let name = Draft::text(&draft, cx).trim().to_string();
        let page = cx.entity();
        let id = entry.id.clone();
        let held = draft.clone();
        let add: Rc<dyn Fn(String, &mut Window, &mut App)> = Rc::new(move |name, window, cx| {
            let (made, held) = (ProviderChange::AddAccount { id: id.clone(), name: name.trim().into() }, held.clone());
            page.update(cx, |page, cx| page.change_then(made, window, cx, move |window, cx| Draft::sent(&held, &name, window, cx)));
        });
        let ready = !locked && !name.is_empty();
        Draft::on_submit(&draft, ready.then(|| add.clone()), cx);
        let input = Input::new(&draft.read(cx).input.clone(), "New account").labelled().description("Its folder's name: up to 64 characters, no leading dot, none of / \\ : * ? \" < > |.").disabled(*locked);
        let button = small("add account", "Add account", Variant::Secondary).disabled(!ready).on_click(move |_, window, cx| add(name.clone(), window, cx));
        Part::new("Accounts").about(words).child(card(rows, cx)).child(div().flex().items_end().gap(px(8.)).child(div().min_w_0().flex_1().child(input)).child(button)).build(cx)
    }

    /// The account `at` of the list, the agent's own login first.
    fn account(&self, at: usize, name: String, shown: &Shown, window: &mut Window, cx: &mut Context<Providers>) -> AnyElement {
        let Shown { entry, account, agents_locked: locked, session, .. } = shown;
        let label = account_label(&name).to_string();
        let line = match self.known(&entry.id, &name, cx) {
            Some(status) => auth_text(Some(&status.auth)),
            None if name.is_empty() => "The agent's own folder".into(),
            None => "Not checked yet".into(),
        };
        // Switching applies to a session of this provider's agent only; Agent CLI switches its own.
        let own = session.as_ref().filter(|session| !session.agent_cli && session.agent == entry.name);
        let page = cx.weak_entity();
        let made = |make: ProviderChange| {
            let page = page.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.change(make.clone(), cx));
            }
        };
        let mut buttons: Vec<AnyElement> = Vec::new();
        if let Some(own) = own.filter(|own| own.account != name) {
            let waits = own.running && entry.id != "cursor";
            let words = if own.running && !waits { "Stop and switch account" } else { "Use in this session" };
            let to = name.clone();
            let switch = small("switch", words, Variant::Ghost).disabled(waits).on_click(cx.listener(move |page, _, _, cx| page.switch_session(to.clone(), cx)));
            buttons.push(if waits { switch.tooltip("A turn is running: switch once it ends") } else { switch }.into_any_element());
        }
        if entry.default_account != name {
            let make = ProviderChange::DefaultAccount { id: entry.id.clone(), name: name.clone() };
            buttons.push(small("default", "Make default", Variant::Ghost).disabled(*locked).on_click(made(make)).into_any_element());
        }
        // The first row is the agent's own folder, which has no place among the accounts.
        if let Some(place) = at.checked_sub(1) {
            let moves = |id: &'static str, glyph: &'static str, to: Option<usize>| {
                let make = ProviderChange::MoveAccount { id: entry.id.clone(), name: name.clone(), to: to.unwrap_or_default() as u32 };
                Button::new(id)
                    .variant(Variant::Ghost)
                    .size_of(crate::ui::kit::button::Size::Sm)
                    .icon(glyph, 16.)
                    .name(format!("Move {label} {id}"))
                    .disabled(*locked || to.is_none())
                    .on_click(made(make))
                    .into_any_element()
            };
            buttons.push(moves("up", "arrow-up", place.checked_sub(1)));
            buttons.push(moves("down", "arrow-down", Some(place + 1).filter(|to| *to < entry.accounts.len())));
            let make = ProviderChange::RemoveAccount { id: entry.id.clone(), name: name.clone() };
            buttons.push(small("remove", "Remove", Variant::Ghost).disabled(*locked).on_click(made(make)).into_any_element());
        }
        let now = name == *account;
        let (over, secondary) = (fade(look(cx).foreground, 0.06), look(cx).text_secondary);
        let (id, to) = (entry.id.clone(), name.clone());
        let pick = text(press(("show", at), format!("Show {label}"), radius::SM, 1., window, cx), 500, 14., 20.)
            .flex()
            .flex_col()
            .items_start()
            .min_w_0()
            .flex_1()
            .child(div().w_full().truncate().child(label.clone()))
            .child(text(div(), 400, 12., 16.).w_full().truncate().text_color(secondary).child(line))
            .on_click(cx.listener(move |page, _, _, cx| page.show_account(&id, &to, cx)));
        div()
            .id(("account", at))
            .aria_selected(now)
            .flex()
            .flex_wrap()
            .min_h(px(48.))
            .items_center()
            .gap_x(px(12.))
            .gap_y(px(4.))
            .px(px(12.))
            .py(px(8.))
            .when(now, |row| row.bg(over))
            .child(pick)
            .children((entry.default_account == name).then(|| Badge::new("default badge", "Default").tone(Tone::Info).small()))
            .children(own.is_some_and(|own| own.account == name).then(|| Badge::new("session badge", "This session").tone(Tone::Success).small()))
            .child(div().flex().items_center().gap(px(4.)).children(buttons))
            .into_any_element()
    }

    fn models(&self, shown: &Shown, window: &mut Window, cx: &mut Context<Providers>) -> AnyElement {
        let Shown { entry, account, status, .. } = shown;
        let status = status.as_deref();
        let models = status.map(|status| status.models.clone()).unwrap_or_default();
        let mut part = Part::new("Models").about(model_source(entry.models));
        if entry.models == ModelSource::Session {
            let (id, account) = (entry.id.clone(), account.clone());
            let load = small("load models", "Load models", Variant::Ghost).loading(shown.checking).disabled(!runnable(entry));
            part = part.action(load.on_click(cx.listener(move |page, _, _, cx| page.load_models(&id, &account, cx))));
        }
        if entry.id == "fx" {
            let steps = status.into_iter().flat_map(|status| &status.steps).filter(|step| step.detail.starts_with("fx login") || step.detail.ends_with("configuration in fx."));
            part = part.children(steps.map(|step| quiet(format!("{} · ", step.name), cx).flex().flex_wrap().child(code(step.detail.clone(), cx))).collect::<Vec<_>>());
        }
        let none = models.is_empty() && matches!(entry.models, ModelSource::Codex | ModelSource::Fx | ModelSource::Kiro);
        let empty = status.filter(|_| none).map(|status| if status.auth.state == AuthState::SignedOut { "Sign in to list the models." } else { "The agent listed no models." });
        if models.len() >= VIRTUAL_FROM {
            let (border, line, ground) = (fade(look(cx).border, 0.6), fade(look(cx).border, 0.5), look(cx).surface);
            let row = |at: usize, _: &mut Window, cx: &mut App| div().h_full().border_b_1().border_color(line).child(model_row(at, &models[at], cx)).into_any_element();
            let list = long_list("models", Role::List, models.len(), 56., 382., row, window, cx).name("Models");
            part = part.child(div().overflow_hidden().rounded(radius::XL).border_1().border_color(border).bg(ground).child(list));
        } else if !models.is_empty() {
            let rows = models.iter().enumerate().map(|(at, model)| model_row(at, model, cx)).collect();
            part = part.child(card(rows, cx));
        }
        part.children(empty.map(|words| quiet(words, cx))).build(cx)
    }

    fn variables(&self, shown: &Shown, window: &mut Window, cx: &mut Context<Providers>) -> AnyElement {
        let entry = &shown.entry;
        let locked = shown.agents_locked || (entry.custom && shown.providers_locked);
        let rows = entry.env.iter().enumerate().map(|(at, variable)| self.variable(at, variable, entry, locked, cx)).collect::<Vec<_>>();
        let name = Draft::of("variable", "", "", window, cx);
        let value = Draft::of("variable value", "", "", window, cx);
        let (named, given) = (Draft::text(&name, cx).trim().to_string(), Draft::text(&value, cx));
        let secret = sensitive(&named);
        let input = value.read(cx).input.clone();
        // A secret's name hides what is typed; the field changes when the name does, not with every drawing.
        let hidden = window.use_keyed_state("hidden value", cx, |_, _| false);
        if *hidden.read(cx) != secret {
            hidden.update(cx, |hidden, _| *hidden = secret);
            input.update(cx, |input, cx| input.set_masked(secret, window, cx));
        }
        let ready = !locked && !named.is_empty() && (!secret || refers(&given));
        let page = cx.entity();
        let set: Rc<dyn Fn(&mut Window, &mut App)> = {
            let (id, name, value) = (entry.id.clone(), name.clone(), value.clone());
            Rc::new(move |window, cx| {
                let made = ProviderChange::SetEnv { id: id.clone(), name: Draft::text(&name, cx).trim().into(), value: Draft::text(&value, cx) };
                let fields = [name.clone(), value.clone()];
                page.update(cx, |page, cx| page.change_then(made, window, cx, move |window, cx| fields.iter().for_each(|field| Draft::clear(field, window, cx))));
            })
        };
        for field in [&name, &value] {
            let set = set.clone();
            let submit = ready.then(|| Rc::new(move |_: String, window: &mut Window, cx: &mut App| set(window, cx)) as Rc<dyn Fn(String, &mut Window, &mut App)>);
            Draft::on_submit(field, submit, cx);
        }
        let source = secrets::source(&input, locked, secret, window, cx);
        let form = div()
            .flex()
            .flex_wrap()
            .items_end()
            .gap(px(8.))
            .child(div().w(px(192.)).min_w_0().child(Input::new(&name.read(cx).input.clone(), "Variable").labelled().disabled(locked)))
            .child(div().min_w_0().flex_1().child(Input::new(&input, if secret { "Secret reference" } else { "Value or reference" }).labelled().disabled(locked)).children(source))
            .child(small("set", "Set", Variant::Secondary).disabled(!ready).on_click(move |_, window, cx| set(window, cx)));
        Part::new("Environment")
            .about("Variables the agent starts with. A secret is never written here: give keychain:<service> or op://<vault>/<item>/<field>, and the window reads it when a session starts.")
            .children((!rows.is_empty()).then(|| card(rows, cx)))
            .child(form)
            .build(cx)
    }

    fn variable(&self, at: usize, variable: &EnvVar, entry: &ProviderEntry, locked: bool, cx: &mut Context<Providers>) -> AnyElement {
        let plain = variable.secret && variable.source == "value";
        let made = ProviderChange::RemoveEnv { id: entry.id.clone(), name: variable.name.clone() };
        let remove = small("remove", "Remove", Variant::Ghost).name(format!("Remove {}", variable.name)).disabled(locked).on_click(cx.listener(move |page, _, _, cx| page.change(made.clone(), cx)));
        plain_row()
            .id(("variable", at))
            .gap(px(12.))
            .child(code(variable.name.clone(), cx).min_w_0().flex_1().truncate())
            .child(Badge::new("source", source_label(variable)).tone(if plain { Tone::Danger } else { Tone::Neutral }).small())
            .child(remove)
            .into_any_element()
    }
}

/// A row of a card, 44 px high at least.
fn plain_row() -> Div {
    div().flex().min_h(px(44.)).items_center().px(px(12.)).py(px(8.))
}

/// Whether a variable of this name holds a secret.
fn sensitive(name: &str) -> bool {
    let name = name.to_uppercase();
    ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL", "AUTH", "COOKIE"].iter().any(|word| name.contains(word))
}

/// Whether `value` says where a secret is kept.
fn refers(value: &str) -> bool {
    value.strip_prefix("keychain:").or_else(|| value.strip_prefix("op://")).is_some_and(|rest| !rest.is_empty())
}

fn about(entry: &ProviderEntry, cx: &App) -> AnyElement {
    let row = |name: &'static str, value: Div| {
        div().flex().gap(px(12.)).child(text(div(), 400, 14., 20.).flex_none().w(px(104.)).text_color(look(cx).text_secondary).child(name)).child(value.min_w_0().flex_1())
    };
    let program = entry.path.clone().unwrap_or_else(|| format!("{}, not on PATH", entry.program));
    let rows = [
        Some(row("Runs as", text(div(), 400, 14., 20.).child(run_path(entry.run)))),
        Some(row("Command", code(entry.runs.join(" "), cx))),
        Some(row("Program", code(program, cx))),
        entry.t3.clone().map(|driver| row("T3 driver", code(driver, cx))),
    ];
    let note = (!entry.note.is_empty()).then(|| quiet(entry.note.clone(), cx));
    div().flex().flex_col().gap(px(8.)).child(div().flex().flex_col().gap(px(6.)).children(rows.into_iter().flatten())).children(note).into_any_element()
}

fn model_row(at: usize, model: &Model, cx: &App) -> AnyElement {
    let name = if model.name.is_empty() { &model.id } else { &model.name };
    let line = [model.description.clone(), efforts_text(model)].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
    div()
        .id(("model", at))
        .flex()
        .flex_col()
        .min_h(px(44.))
        .justify_center()
        .gap(px(2.))
        .px(px(12.))
        .py(px(8.))
        .child(
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .child(text(div(), 500, 14., 20.).min_w_0().truncate().child(name.clone()))
                .children(model.default.then(|| Badge::new("default", "Default").tone(Tone::Info).small()))
                .child(code(model.id.clone(), cx).ml_auto().max_w(gpui_kit::relative(0.5)).truncate().text_color(look(cx).text_secondary)),
        )
        .children((!line.is_empty()).then(|| quiet(line, cx).truncate()))
        .into_any_element()
}

fn steps(entry: &ProviderEntry, status: Option<&ProviderStatus>, window: &mut Window, cx: &mut App) -> AnyElement {
    let part = Part::new("Diagnostics").action(copy("copy diagnostics", "Copy diagnostics", diagnostics(entry, status), window, cx));
    let Some(status) = status.filter(|status| !status.steps.is_empty()) else {
        return part.child(quiet(if entry.enabled { "No check has run yet." } else { "Turned off: no check runs." }, cx)).build(cx);
    };
    let look = look(cx);
    let row = |(at, step): (usize, &ade_host::providers::Step)| {
        let (glyph, color, word) = if step.ok { ("circle-check", look.success, "passed") } else { ("circle-x", look.danger, "failed") };
        div()
            .id(("step", at))
            .role(Role::ListItem)
            .aria_label(format!("{}: {word}", step.name))
            .flex()
            .items_start()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .child(div().mt(px(2.)).text_color(color).child(icon(glyph, 16.)))
            .child(div().min_w_0().flex_1().child(text(div(), 400, 14., 20.).child(step.name.clone())).child(quiet(step.detail.clone(), cx)))
            .into_any_element()
    };
    let rows = status.steps.iter().enumerate().map(row).collect();
    part.child(card(rows, cx)).build(cx)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Accounts,
    Models,
    Usage,
}

impl Kind {
    fn command(self) -> &'static str {
        match self {
            Kind::Accounts => "/account",
            Kind::Models => "/model",
            Kind::Usage => "/usage",
        }
    }
}

/// What Agent CLI answered last, and what it said to the pick before that.
#[derive(Default)]
struct Panel {
    now: Option<(Kind, Rc<SessionReply>)>,
    said: String,
}

/// The names the session's plugins give an account.
fn labels(plugins: &[PluginStatus], provider: &str, account: &str) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    for label in plugins.iter().flat_map(|plugin| &plugin.labels).filter(|label| label.provider == provider && label.account == account) {
        if !labels.contains(&label.label) {
            labels.push(label.label.clone());
        }
    }
    labels
}

/// Agent CLI's own accounts, models and usage, read from a live `agent serve` session with its slash commands.
fn agent_cli(session: Option<&SessionLink>, window: &mut Window, cx: &mut App) -> AnyElement {
    let Some(session) = session.filter(|session| session.slash_commands) else {
        return Part::new("Agent CLI").about("Open a thread to see its models, limits and plugins here.").build(cx);
    };
    let of = session.id.clone();
    let plugins = query::blocking(format!("session-plugins/{of}"), move |app| Ok(session_plugin_status(app.state(), app.state(), of.clone())), cx);
    query::refresh_on("session-plugin-status", "session-plugins/", cx);
    follow(&plugins, window, cx);
    let plugins = plugins.data(cx).cloned().unwrap_or_default();
    let panel = window.use_keyed_state("panel", cx, |_, _| Panel::default());
    let work = Work::of("asking", window, cx);
    let busy = work.read(cx).busy;
    // `first` is a pick, whose answer stands over the panel it changed.
    let ask = |kind: Kind, first: Option<String>| {
        let (panel, work, id): (Entity<Panel>, _, _) = (panel.clone(), work.clone(), session.id.clone());
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let (panel, id, first) = (panel.clone(), id.clone(), first.clone());
            let asks = move |cx: &mut App| {
                host::call(
                    move |app| async move {
                        let said = match first {
                            Some(command) => Some(session_action(app.clone(), id.clone(), SessionAction::Command, command).await?.text),
                            None => None,
                        };
                        Ok((said, session_action(app, id, SessionAction::Command, kind.command().into()).await?))
                    },
                    cx,
                )
            };
            let answered = move |(said, reply): (Option<String>, SessionReply), cx: &mut App| {
                let said = said.unwrap_or_else(|| panel.read(cx).said.clone());
                put(&panel, Panel { now: Some((kind, Rc::new(reply))), said }, cx);
            };
            Work::run(&work, asks, answered, cx);
        }
    };
    let choices = [("accounts", "Accounts", Kind::Accounts), ("models", "Models", Kind::Models), ("usage", "Usage", Kind::Usage)]
        .map(|(id, label, kind)| small(id, label, Variant::Secondary).disabled(busy).on_click(ask(kind, None)));
    let Panel { now, said } = panel.read(cx);
    let (error, danger, back) = (work.read(cx).error.clone(), look(cx).danger, look(cx).surface_muted);
    let use_it = |command: &str, kind: Kind| small("use", "Use", Variant::Ghost).disabled(busy).on_click(ask(kind, Some(command.to_string())));
    let rows: Vec<AnyElement> = match now {
        Some((Kind::Accounts, reply)) => cli_accounts(reply)
            .into_iter()
            .enumerate()
            .map(|(at, account)| {
                let line = std::iter::once(account.state.clone()).chain(labels(&plugins, &account.provider, &account.name)).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
                let end = if account.current { Badge::new("in use", "In use").tone(Tone::Success).small().into_any_element() } else { use_it(&account.command, Kind::Accounts).into_any_element() };
                let words = div().min_w_0().flex_1().child(text(div(), 500, 14., 20.).truncate().child(format!("{} · {}", account.provider, account.name))).child(quiet(line, cx).truncate());
                plain_row().id(("cli account", at)).gap(px(12.)).child(words).child(end).into_any_element()
            })
            .collect(),
        Some((Kind::Models, reply)) => cli_models(reply)
            .into_iter()
            .enumerate()
            .map(|(at, model)| {
                let words = text(div(), 400, 14., 20.).min_w_0().flex_1().truncate().child(model.label.clone());
                plain_row().id(("cli model", at)).gap(px(12.)).child(words).child(use_it(&model.command, Kind::Models)).into_any_element()
            })
            .collect(),
        _ => Vec::new(),
    };
    let answer = now.as_ref().filter(|_| rows.is_empty()).and_then(|(kind, reply)| match kind {
        Kind::Usage => {
            let words: SharedString = if reply.text.is_empty() { "Agent CLI reported no usage.".into() } else { reply.text.clone().into() };
            let block = text(div(), 400, 12., 16.).font_family(mono_family(cx)).p(px(12.)).child(words);
            Some(div().overflow_hidden().rounded(radius::XL).bg(back).child(ScrollArea::plain("cli usage", ScrollbarAxis::Vertical).max_h(px(256.)).child(block)).into_any_element())
        }
        _ => (!reply.text.is_empty()).then(|| quiet(reply.text.clone(), cx).into_any_element()),
    });
    Part::new("Agent CLI")
        .about("Read from this session's CLI with /account, /model and /usage.")
        .child(div().flex().flex_wrap().gap(px(8.)).children(choices))
        .children((!error.is_empty()).then(|| quiet(error, cx).id("cli error").role(Role::Alert).text_color(danger)))
        .children((!said.is_empty()).then(|| quiet(said.clone(), cx).id("cli said").role(Role::Status)))
        .children((!rows.is_empty()).then(|| card(rows, cx)))
        .children(answer)
        .build(cx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::PluginAccountLabel;

    #[test]
    fn a_secret_is_known_by_its_name_and_given_by_reference() {
        assert!(["api_key", "GH_TOKEN", "Authorization"].iter().all(|name| sensitive(name)));
        assert!(!sensitive("HOME"));
        assert!(refers("keychain:x") && refers("op://a"));
        assert!(!refers("keychain:") && !refers("sk-1"));
    }

    #[test]
    fn a_plugins_label_of_an_account_is_shown_once() {
        let label = |account: &str, label: &str| PluginAccountLabel { provider: "openai".into(), account: account.into(), label: label.into() };
        let plugin = PluginStatus { labels: vec![label("work", "team"), label("work", "team"), label("home", "own")], ..Default::default() };
        assert_eq!(labels(&[plugin.clone(), plugin], "openai", "work"), ["team"]);
    }
}
