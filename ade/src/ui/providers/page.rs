//! Settings → Providers: every agent the window can run with its status, accounts, models and limits, and what a
//! session does when its account's limit is reached. T3's layout: from 768 px a list of 272 px beside the provider's
//! detail, one column below (`providers-page.tsx`).

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use ade_host::ipc::{SessionAction, session_action};
use ade_host::providers::chatgpt::provider_chatgpt;
use ade_host::providers::fx::provider_fx_update;
use ade_host::providers::grok::provider_grok_switch;
use ade_host::providers::setup::{provider_codex_key_login, provider_install_command};
use ade_host::providers::{
    AuthAction, ModelSource, ProviderChange, ProviderEntry, ProviderStatus, ProvidersView, RunPath, SessionLimits, TerminalCommand, provider_auth_command, provider_change, provider_status,
    providers_view, session_limits, session_switch_account,
};
use ade_host::shell::AppHandle;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FocusHandle, Role, SharedString, Subscription, Task, Window, div, px};
use serde::Deserialize;

use super::acp_login::{OnTerminal, command_of};
use super::antigravity::Connection;
use super::bars::fill;
use super::detail::{REGISTRY, Shown, mark};
use super::model::{VIRTUAL_FROM, health, move_index, offered_providers, row_status, session_link, shown_account};
use super::parts::{muted, quiet, read, small, status, titled};
use super::{accounts, acp_login, add, antigravity, failover, forms, grok, history, maintenance, opencode, preferences, registry};
use crate::host;
use crate::look::{fade, look, page_width, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::alert::{Alert, Tone};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::settings::background::{repeat_while_idle, schedule};
use crate::ui::settings::{generators, policy};
use crate::ui::usage::plan::usage_button;
use crate::ui::usage::quota::UsageProviders;

pub const PROVIDERS: &str = "providers";
/// A row's height in the list, T3's `min-h-18`.
const ROW: f32 = 72.;
/// From this width the list stands beside the detail.
const BESIDE: f32 = 768.;

pub fn status_key(id: &str, account: &str) -> String {
    format!("provider-status/{id}/{account}")
}

fn runnable(entry: &ProviderEntry) -> bool {
    entry.enabled && entry.path.is_some()
}

/// The separate ChatGPT connection of a Codex account.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct ChatGpt {
    pub active: bool,
    pub locked: bool,
}

/// A check the page asked for beside the answers it keeps: how many run, and why the last one failed.
#[derive(Default)]
struct Check {
    running: usize,
    failure: String,
}

/// A status that lists no models after a check without a session keeps those the last one had.
fn kept_models(before: Option<&ProviderStatus>, mut now: ProviderStatus, source: ModelSource) -> ProviderStatus {
    if let Some(before) = before.filter(|_| source == ModelSource::Session && now.models.is_empty()) {
        now.models = before.models.clone();
    }
    now
}

pub struct Providers {
    session: Option<String>,
    project: Option<String>,
    view: Held<ProvidersView>,
    linked: Option<Held<SessionLimits>>,
    picked: Option<String>,
    shown: HashMap<String, String>,
    statuses: HashMap<String, Held<ProviderStatus>>,
    checks: HashMap<String, Check>,
    /// The switch of the maintenance, None until it is known.
    checks_on: Option<bool>,
    chatgpt: HashMap<String, Held<ChatGpt>>,
    usage: gpui_kit::Entity<UsageProviders>,
    error: SharedString,
    confirm_fx: bool,
    /// An install, a key or the ChatGPT connection is on its way.
    pub(super) busy: bool,
    signing: bool,
    adding: Option<crate::ui::kit::dialog::Handle>,
    /// Moves on every half minute, so "checked 3 min ago" and the resets stay true.
    pub(super) now: i64,
    /// What the page has across.
    room: f32,
    focus: FocusHandle,
    rows: HashMap<String, FocusHandle>,
    repeat: Option<(u64, Task<()>)>,
    follows: Vec<Subscription>,
    _clock: Task<()>,
}

/// The provider a change is about, when it is one that is there.
fn changed(made: &ProviderChange) -> Option<String> {
    match made {
        ProviderChange::Enable { id, .. }
        | ProviderChange::AddAccount { id, .. }
        | ProviderChange::RemoveAccount { id, .. }
        | ProviderChange::DefaultAccount { id, .. }
        | ProviderChange::MoveAccount { id, .. }
        | ProviderChange::SetEnv { id, .. }
        | ProviderChange::RemoveEnv { id, .. } => Some(id.clone()),
        ProviderChange::AddCustom { .. } | ProviderChange::RemoveCustom { .. } | ProviderChange::Failover { .. } => None,
    }
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

impl Providers {
    /// `session` is the chat's, for the account it runs on and its Agent CLI.
    pub fn new(session: Option<String>, project: Option<String>, room: f32, cx: &mut Context<Providers>) -> Providers {
        // The message field shares this answer and takes one of the last half minute; the page wants it as it is now.
        let view = query::blocking(PROVIDERS, |app| Ok(providers_view(app.state())), cx).fresh_for(Duration::ZERO, cx);
        let linked = session.clone().map(|id| query::blocking(format!("session-limits/{id}"), move |app| session_limits(app, id.clone()), cx));
        query::reopened(&view, cx);
        if let Some(linked) = &linked {
            query::reopened(linked, cx);
        }
        let mut follows = vec![query::watch(&view, cx)];
        follows.extend(linked.as_ref().map(|linked| query::watch(linked, cx)));
        let _clock = cx.spawn(async |page, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(30)).await;
                let ticked = page.update(cx, |page: &mut Providers, cx| {
                    page.now = now();
                    cx.notify();
                });
                if ticked.is_err() {
                    return;
                }
            }
        });
        Providers {
            session,
            project,
            view,
            linked,
            picked: None,
            shown: HashMap::new(),
            statuses: HashMap::new(),
            checks: HashMap::new(),
            checks_on: None,
            chatgpt: HashMap::new(),
            usage: cx.new(UsageProviders::new),
            error: SharedString::default(),
            confirm_fx: false,
            busy: false,
            signing: false,
            adding: None,
            now: now(),
            room,
            focus: cx.focus_handle(),
            rows: HashMap::new(),
            repeat: None,
            follows,
            _clock,
        }
    }

    /// The status of `id` under `account`, asked for once; the host answers with the last one while it is fresh.
    fn status(&mut self, id: &str, account: &str, cx: &mut Context<Providers>) -> Held<ProviderStatus> {
        let key = status_key(id, account);
        if let Some(held) = self.statuses.get(&key) {
            return held.clone();
        }
        let of = (id.to_string(), account.to_string());
        let held = query::query(key.clone(), move |app| provider_status(app, of.0.clone(), of.1.clone(), false, false), cx).fresh_for(Duration::from_secs(300), cx);
        self.follows.push(query::watch(&held, cx));
        self.statuses.insert(key, held.clone());
        held
    }

    /// The status the page already has of an account; none is probed for this.
    pub(super) fn known(&self, id: &str, account: &str, cx: &App) -> Option<Rc<ProviderStatus>> {
        self.statuses.get(&status_key(id, account))?.data(cx).cloned()
    }

    pub(super) fn chatgpt(&self, account: &str, cx: &App) -> Option<ChatGpt> {
        self.chatgpt.get(account)?.data(cx).map(|now| **now)
    }

    fn ask_chatgpt(&mut self, account: &str, cx: &mut Context<Providers>) {
        if !self.chatgpt.contains_key(account) {
            let of = account.to_string();
            let ask = move |app: AppHandle| {
                let of = of.clone();
                async move { read::<ChatGpt>(provider_chatgpt(app, of, "read".into()).await?) }
            };
            let held = query::query(format!("codex-chatgpt/{account}"), ask, cx);
            self.follows.push(query::watch(&held, cx));
            self.chatgpt.insert(account.into(), held);
        }
    }

    pub(super) fn show_account(&mut self, id: &str, account: &str, cx: &mut Context<Providers>) {
        self.shown.insert(id.into(), account.into());
        cx.notify();
    }

    fn offered(&self, cx: &App) -> Vec<ProviderEntry> {
        self.view.data(cx).map(|view| offered_providers(view)).unwrap_or_default()
    }

    fn selected(&self, cx: &App) -> Option<(ProviderEntry, String)> {
        let mut offered = self.offered(cx);
        let at = offered.iter().position(|entry| Some(&entry.id) == self.picked.as_ref()).unwrap_or(0);
        let entry = (at < offered.len()).then(|| offered.swap_remove(at))?;
        let account = shown_account(&entry, self.shown.get(&entry.id));
        Some((entry, account))
    }

    fn failed(&mut self, error: impl Into<SharedString>, cx: &mut Context<Providers>) {
        self.error = error.into();
        cx.notify();
    }

    /// Checks `id` under `account` again; `models` lets an ACP agent start to name its models.
    pub(super) fn check(&mut self, id: &str, account: &str, models: bool, cx: &mut Context<Providers>) {
        self.recheck(id, account, models, false, cx).detach();
    }

    fn recheck(&mut self, id: &str, account: &str, models: bool, idle: bool, cx: &mut Context<Providers>) -> Task<Result<(), String>> {
        let key = status_key(id, account);
        let source = self.offered(cx).iter().find(|entry| entry.id == id).map_or(ModelSource::None, |entry| entry.models);
        self.checks.entry(key.clone()).or_default().running += 1;
        cx.notify();
        let of = (id.to_string(), account.to_string());
        let answer = host::call(move |app| provider_status(app, of.0, of.1, true, models), cx);
        // The answer has its place, asked for or not.
        self.status(id, account, cx);
        cx.spawn(async move |page, cx| {
            let answer = answer.await;
            let failed = answer.as_ref().map(|_| ()).map_err(String::clone);
            let _ = page.update(cx, |page, cx| {
                let check = page.checks.entry(key.clone()).or_default();
                check.running = check.running.saturating_sub(1);
                check.failure = failed.clone().err().unwrap_or_default();
                if let Ok(status) = answer {
                    let before = page.statuses.get(&key).and_then(|held| held.data(cx).cloned());
                    let status = if idle { kept_models(before.as_deref(), status, source) } else { status };
                    query::set(&key, status, cx);
                }
                cx.notify();
            });
            failed
        })
    }

    /// Starts an ACP agent once to name its models, unless the checks are off.
    pub(super) fn load_models(&mut self, id: &str, account: &str, cx: &mut Context<Providers>) {
        if self.checks_on == Some(false) { self.failed("Enable Provider update checks to refresh models.", cx) } else { self.check(id, account, true, cx) }
    }

    fn check_all(&mut self, cx: &mut Context<Providers>) {
        for entry in self.offered(cx).iter().filter(|entry| runnable(entry)) {
            self.check(&entry.id, &entry.default_account, false, cx);
        }
    }

    /// Only the accounts shown on the page. A health check never starts an ACP session to list models.
    fn check_health(&mut self, cx: &mut Context<Providers>) -> Task<Result<(), String>> {
        let selected = self.selected(cx);
        let mut checks = Vec::new();
        for entry in self.offered(cx).iter().filter(|entry| runnable(entry)) {
            let other = selected.as_ref().filter(|(now, account)| now.id == entry.id && *account != entry.default_account).map(|(_, account)| account.clone());
            for account in std::iter::once(entry.default_account.clone()).chain(other) {
                checks.push(self.recheck(&entry.id, &account, false, true, cx));
            }
        }
        cx.spawn(async move |_, _| {
            let mut first = Ok(());
            for check in checks {
                first = first.and(check.await);
            }
            first
        })
    }

    /// Repeats the checks on the profile's interval, and not at all until that is known.
    fn repeat_checks(&mut self, least: u64, window: &mut Window, cx: &mut Context<Providers>) {
        let profile = schedule(window, cx).map_or(0, |now| u64::from(now.health_check_seconds));
        let any = self.offered(cx).iter().any(runnable);
        let every = (any && profile > 0).then(|| profile.max(least));
        if self.repeat.as_ref().map(|(every, _)| *every) == every {
            return;
        }
        let (free, run) = (cx.weak_entity(), cx.weak_entity());
        self.repeat = every.map(|every| {
            let free = move |cx: &App| {
                free.upgrade().is_some_and(|page| {
                    let page = page.read(cx);
                    let adds = page.adding.as_ref().is_some_and(|adding| adding.is_open(cx));
                    !adds && !page.signing && page.checks.values().all(|check| check.running == 0) && page.statuses.values().all(|held| !held.read(cx).loading)
                })
            };
            let task = move |cx: &mut App| run.update(cx, |page, cx| page.check_health(cx)).unwrap_or_else(|_| Task::ready(Ok(())));
            (every, repeat_while_idle(Duration::from_secs(every), free, task, cx))
        });
    }

    /// The open thread's CLI reads the accounts again; a thread that starts later reads them itself.
    fn sync_thread(&self, cx: &mut Context<Providers>) {
        let linked = self.linked.as_ref().and_then(|linked| linked.data(cx)).is_some_and(|now| now.slash_commands);
        if let Some(id) = self.session.clone().filter(|_| linked) {
            host::call(|app| session_action(app, id, SessionAction::Command, "/account --sync".into()), cx).detach();
        }
    }

    /// Makes the change; what comes back is why it was refused.
    fn apply(&mut self, made: ProviderChange, cx: &mut Context<Providers>) -> Task<Result<(), String>> {
        let id = changed(&made);
        let answer = host::blocking(move |app| provider_change(app.state(), app.state(), made), cx);
        cx.spawn(async move |page, cx| {
            let view = answer.await?;
            let _ = page.update(cx, |page, cx| page.applied(id, view, cx));
            Ok(())
        })
    }

    /// Shows what the host answered to a change of the provider `id`.
    fn applied(&mut self, id: Option<String>, view: ProvidersView, cx: &mut Context<Providers>) {
        query::set(PROVIDERS, view, cx);
        // The host forgot the provider's statuses, and a session's accounts may have changed.
        if let Some(id) = &id {
            query::invalidate(&format!("provider-status/{id}/"), cx);
        }
        query::invalidate("session-limits", cx);
        if id.as_deref() == Some("antigravity") {
            self.sync_thread(cx);
        }
    }

    pub(super) fn change(&mut self, made: ProviderChange, cx: &mut Context<Providers>) {
        let applied = self.apply(made, cx);
        cx.spawn(async move |page, cx| {
            let failure = applied.await.err().unwrap_or_default();
            let _ = page.update(cx, |page, cx| page.failed(failure, cx));
        })
        .detach();
    }

    /// `change`, with what follows once it is written.
    pub(super) fn change_then(&mut self, made: ProviderChange, window: &mut Window, cx: &mut Context<Providers>, done: impl FnOnce(&mut Window, &mut App) + 'static) {
        let id = changed(&made);
        let answer = host::blocking(move |app| provider_change(app.state(), app.state(), made), cx);
        cx.spawn_in(window, async move |page, cx| {
            let answer = answer.await;
            let _ = page.update_in(cx, |page, window, cx| match answer {
                Ok(view) => {
                    // In the frame that shows the change: a field is empty before the next name goes in.
                    page.applied(id, view, cx);
                    page.failed(String::new(), cx);
                    window.defer(cx, done);
                }
                Err(failure) => page.failed(failure, cx),
            });
        })
        .detach();
    }

    pub(super) fn auth(&mut self, action: AuthAction, method: Option<String>, window: &mut Window, cx: &mut Context<Providers>) {
        let Some((entry, account)) = self.selected(cx) else { return };
        let of = (entry.id.clone(), account.clone());
        let command = host::blocking(move |app| provider_auth_command(app.state(), app.state(), app.state(), of.0, of.1, action, method), cx);
        self.terminal_for(command, entry.id, account, false, window, cx);
    }

    /// Opens the terminal of the command that comes, or says why there is none.
    fn terminal_for(&mut self, command: Task<Result<TerminalCommand, String>>, id: String, account: String, chatgpt: bool, window: &mut Window, cx: &mut Context<Providers>) {
        cx.spawn_in(window, async move |page, cx| {
            let command = command.await;
            let _ = page.update_in(cx, |page, window, cx| {
                page.busy = false;
                match command {
                    Ok(command) => {
                        page.error = SharedString::default();
                        page.terminal(command, id, account, chatgpt, window, cx);
                    }
                    Err(error) => page.failed(error, cx),
                }
            });
        })
        .detach();
    }

    fn terminal(&mut self, command: TerminalCommand, id: String, account: String, chatgpt: bool, window: &mut Window, cx: &mut Context<Providers>) {
        self.signing = true;
        cx.notify();
        let page = cx.weak_entity();
        let closed = move |success: bool, window: &mut Window, cx: &mut App| {
            let (id, account) = (id.clone(), account.clone());
            let _ = page.update(cx, |page, cx| {
                page.signing = false;
                cx.notify();
                if chatgpt {
                    if success {
                        page.connect(&account, "activate", window, cx);
                    }
                    return;
                }
                // The CLI may have signed in or out: check again rather than show what was. The check writes the
                // account file the thread then reads.
                query::invalidate(PROVIDERS, cx);
                let checked = page.recheck(&id, &account, false, false, cx);
                cx.spawn(async move |page, cx| {
                    let _ = checked.await;
                    let _ = page.update(cx, |page, cx| {
                        if id == "antigravity" {
                            page.sync_thread(cx)
                        }
                    });
                })
                .detach();
            });
        };
        // The dialog may not open while this page is being changed.
        window.defer(cx, move |window, cx| crate::ui::terminal::sign_in(command, closed, window, cx));
    }

    pub(super) fn install_agent(&mut self, window: &mut Window, cx: &mut Context<Providers>) {
        let Some((entry, account)) = self.selected(cx).filter(|_| !self.busy && !self.signing) else { return };
        self.start(cx);
        let id = entry.id.clone();
        let command = host::blocking(move |app| provider_install_command(app.state(), id), cx);
        self.terminal_for(command, entry.id, account, false, window, cx);
    }

    fn update_fx(&mut self, window: &mut Window, cx: &mut Context<Providers>) {
        let Some((entry, account)) = self.selected(cx).filter(|_| !self.busy && !self.signing && self.confirm_fx) else { return };
        self.start(cx);
        self.confirm_fx = false;
        let command = host::blocking(|app| provider_fx_update(app.state(), true), cx);
        self.terminal_for(command, entry.id, account, false, window, cx);
    }

    fn start(&mut self, cx: &mut Context<Providers>) {
        (self.busy, self.error) = (true, SharedString::default());
        cx.notify();
    }

    pub(super) fn key_login(&mut self, cx: &mut Context<Providers>) {
        let Some((entry, account)) = self.selected(cx).filter(|_| !self.busy && !self.signing) else { return };
        self.start(cx);
        let of = account.clone();
        let signed = host::call(move |app| async move { provider_codex_key_login(app.state(), app.state(), of).await }, cx);
        cx.spawn(async move |page, cx| {
            let signed = signed.await;
            let _ = page.update(cx, |page, cx| {
                page.busy = false;
                match signed {
                    Ok(()) => page.check(&entry.id, &account, false, cx),
                    Err(error) => page.failed(error, cx),
                }
            });
        })
        .detach();
    }

    /// Connects Codex' `account` to ChatGPT, goes over to that connection or back to the CLI's own login.
    fn connect(&mut self, account: &str, action: &'static str, window: &mut Window, cx: &mut Context<Providers>) {
        self.start(cx);
        let of = account.to_string();
        let answer = host::call(move |app| provider_chatgpt(app, of, action.into()), cx);
        let account = account.to_string();
        if action == "connect" {
            let command = cx.spawn(async move |_, _| command_of(answer.await?).ok_or("Could not start sign-in.".to_string()));
            return self.terminal_for(command, "codex".into(), account, true, window, cx);
        }
        cx.spawn(async move |page, cx| {
            let answer = answer.await.and_then(read::<ChatGpt>);
            let _ = page.update(cx, |page, cx| {
                page.busy = false;
                match answer {
                    Ok(now) => {
                        query::set(&format!("codex-chatgpt/{account}"), now, cx);
                        ["providers", "session-limits", "usage-limits"].iter().for_each(|key| query::invalidate(key, cx));
                        page.check("codex", &account, false, cx);
                    }
                    Err(error) => page.failed(error, cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn switch_session(&mut self, to: String, cx: &mut Context<Providers>) {
        let Some(id) = self.session.clone() else { return };
        let grok = self.selected(cx).is_some_and(|(entry, _)| entry.id == "cursor");
        let running = self.linked.as_ref().and_then(|linked| linked.data(cx)).filter(|now| grok && now.running && now.session == id).map(|now| now.account.clone());
        let switched = match running {
            Some(expected) => host::call(move |app| provider_grok_switch(app, id, expected, to), cx),
            None => host::blocking(move |app| session_switch_account(app, id, to), cx),
        };
        cx.spawn(async move |page, cx| {
            let failure = switched.await.err().unwrap_or_default();
            let _ = page.update(cx, |page, cx| {
                page.failed(failure, cx);
                query::invalidate("session-limits", cx);
            });
        })
        .detach();
    }

    pub(super) fn add(&mut self, window: &mut Window, cx: &mut Context<Providers>) {
        let (page, registry) = (cx.weak_entity(), cx.weak_entity());
        let add = move |name: String, command: Vec<String>, cx: &mut App| {
            let id = format!("custom:{name}");
            let applied = page.update(cx, |page, cx| page.apply(ProviderChange::AddCustom { name, command }, cx));
            let page = page.clone();
            cx.spawn(async move |cx| {
                applied.map_err(|error| error.to_string())?.await?;
                let _ = page.update(cx, |page, cx| page.pick(id, cx));
                Ok(())
            })
        };
        let added = move |id: String, cx: &mut App| {
            let _ = registry.update(cx, |page, cx| page.pick(id, cx));
        };
        let page = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let handle = add::open(Rc::new(add), Rc::new(added), true, window, cx);
            let _ = page.update(cx, |page, _| page.adding = Some(handle));
        });
    }

    fn pick(&mut self, id: String, cx: &mut Context<Providers>) {
        self.picked = Some(id);
        self.confirm_fx = false;
        cx.notify();
    }

    // --- What belongs to one agent alone --------------------------------------------------------------------------

    fn own(&mut self, entry: &ProviderEntry, account: &str, locked: bool, launch_locked: bool, window: &mut Window, cx: &mut Context<Providers>) -> Vec<AnyElement> {
        let id = entry.id.as_str();
        let runs = runnable(entry);
        let mut parts: Vec<AnyElement> = Vec::new();
        let on_terminal: OnTerminal = {
            let (page, id, account) = (cx.weak_entity(), entry.id.clone(), account.to_string());
            Rc::new(move |command, window, cx| {
                let _ = page.update(cx, |page, cx| page.terminal(command, id.clone(), account.clone(), false, window, cx));
            })
        };
        if id == "codex" {
            parts.extend(self.connection(account, runs, cx));
        }
        if entry.custom && entry.run == RunPath::Acp && runs {
            let (page, of, account) = (cx.weak_entity(), entry.id.clone(), account.to_string());
            let refresh = move |_: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.load_models(&of, &account, cx));
            };
            parts.push(window.with_id("acp-login", |window| acp_login::login(id, locked, on_terminal.clone(), Rc::new(refresh), window, cx)));
        }
        if id == "agent-serve" {
            let (page, of, account) = (cx.weak_entity(), entry.id.clone(), account.to_string());
            let changed = move |cx: &mut App| {
                let _ = page.update(cx, |page, cx| {
                    page.check(&of, &account, false, cx);
                    page.sync_thread(cx);
                });
            };
            parts.push(window.with_id("agent-accounts", |window| accounts::accounts(locked, runs, Rc::new(changed), window, cx)));
        }
        if id == "antigravity" {
            parts.push(window.with_id("runtime", |window| antigravity::runtime(entry.enabled, locked, window, cx)));
            let (page, saved) = (cx.weak_entity(), cx.weak_entity());
            let connection = Connection {
                account: account.into(),
                enabled: entry.enabled,
                installed: entry.path.is_some(),
                locked,
                auth: Rc::new(move |action, window, cx| {
                    let _ = page.update(cx, |page, cx| page.auth(action, None, window, cx));
                }),
                saved: Rc::new(move |cx| {
                    let _ = saved.update(cx, |page, cx| page.sync_thread(cx));
                }),
            };
            parts.extend(window.with_id(SharedString::from(format!("antigravity:{account}")), |window| antigravity::connection(connection, window, cx)));
        }
        if id == "cursor" && entry.enabled {
            parts.push(window.with_id(SharedString::from(format!("grok:{account}")), |window| grok::key(account, locked, window, cx)));
        }
        if id == "fx" && runs && !locked {
            parts.push(self.fx(cx));
        }
        if id == "opencode" {
            parts.extend(window.with_id("opencode", |window| opencode::server(!entry.enabled || locked, on_terminal, window, cx)));
        }
        if matches!(entry.run, RunPath::Acp | RunPath::Codex) {
            parts.push(window.with_id("models", |window| forms::models(id, locked, window, cx)));
        }
        parts.extend(window.with_id("launch", |window| forms::launch(id, self.project.clone(), locked, window, cx)));
        if matches!(id, "codex" | "claudeAgent" | "pi" | "kiro" | "fx" | "muse") {
            parts.extend(window.with_id(SharedString::from(format!("profile:{account}")), |window| forms::profile(id, account, locked, launch_locked, window, cx)));
        }
        if runs && entry.run == RunPath::Acp {
            parts.push(window.with_id(SharedString::from(format!("history:{account}")), |window| history::sessions(id, account, self.project.clone(), window, cx)));
        }
        if let [first, registered, ..] = entry.command.as_slice()
            && first == REGISTRY
        {
            parts.push(window.with_id("registry", |window| registry::installation(registered, locked, window, cx)));
        }
        parts
    }

    fn connection(&mut self, account: &str, runs: bool, cx: &mut Context<Providers>) -> Option<AnyElement> {
        let now = self.chatgpt(account, cx)?;
        let words = if now.active {
            "ChatGPT manages usage and credits for this account. Switching back keeps the separate ChatGPT sign-in."
        } else {
            "Sign in with the installed Codex CLI in a separate profile. Your threads move to it, with their history, at their next message."
        };
        let (label, action) = if now.active { ("Use existing CLI", "existing") } else { ("Connect a ChatGPT account instead", "connect") };
        let account = account.to_string();
        let go = small("chatgpt", label, Variant::Primary)
            .disabled(self.busy || self.signing || now.locked || (!now.active && !runs))
            .on_click(cx.listener(move |page, _, window, cx| page.connect(&account, action, window, cx)));
        let muted = look(cx).text_muted;
        let part = text(div(), 400, 14., 20.)
            .id("chatgpt connection")
            .role(Role::Region)
            .aria_label("ChatGPT connection")
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_color(muted).child(words))
            .child(div().flex().flex_wrap().gap(px(8.)).child(go).children(now.active.then(|| usage_button(cx))));
        Some(part.into_any_element())
    }

    fn fx(&self, cx: &mut Context<Providers>) -> AnyElement {
        let (off, asks) = (self.busy || self.signing, self.confirm_fx);
        let words = "Update the standalone fx CLI or the Homebrew fx-agent formula. Use the original package manager for other installations. Changing permission modes reloads the session and can also update the CLI default.";
        let ask = Button::new("fx").variant(Variant::Secondary).label(if asks { "Cancel" } else { "Update fx" }).disabled(off).on_click(cx.listener(|page, _, _, cx| {
            page.confirm_fx = !page.confirm_fx;
            cx.notify();
        }));
        let confirm = asks.then(|| Button::new("confirm fx").label("Confirm update").disabled(off).on_click(cx.listener(|page, _, window, cx| page.update_fx(window, cx))));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .border_t_1()
            .border_color(look(cx).border)
            .py(px(12.))
            .child(muted(words, cx))
            .child(div().flex().gap(px(8.)).child(ask).children(confirm))
            .into_any_element()
    }

    // --- The list -------------------------------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn list(&mut self, providers: &[ProviderEntry], selected: &str, locked: bool, adds: bool, beside: bool, window: &mut Window, cx: &mut Context<Providers>) -> AnyElement {
        let rows: Vec<AnyElement> = providers.iter().enumerate().map(|(at, entry)| self.row(at, entry, entry.id == selected, locked, window, cx)).collect();
        let (border, ground, over, secondary) = (fade(look(cx).border, 0.6), fade(look(cx).surface_muted, 0.3), fade(look(cx).foreground, 0.04), look(cx).text_secondary);
        let order: Vec<String> = providers.iter().map(|entry| entry.id.clone()).collect();
        let keys = cx.listener(move |page, event: &gpui_kit::KeyDownEvent, window, cx| {
            let Some(at) = order.iter().position(|id| page.rows.get(id).is_some_and(|focus| focus.is_focused(window))) else { return };
            let Some(to) = move_index(&event.keystroke.key, at, order.len()).filter(|_| !event.keystroke.modifiers.modified()) else { return };
            cx.stop_propagation();
            window.prevent_default();
            if let Some(focus) = page.rows.get(&order[to]).cloned() {
                window.focus(&focus, cx);
            }
            page.pick(order[to].clone(), cx);
        });
        let list = div().id("providers list").role(Role::List).aria_label("Providers").on_key_down(keys).children(rows);
        let list = if providers.len() >= VIRTUAL_FROM {
            ScrollArea::plain("providers scroll", gpui_kit::base::ScrollbarAxis::Vertical).max_h(px(640.)).child(list).into_any_element()
        } else {
            list.into_any_element()
        };
        let add = adds.then(|| {
            let focus = window.use_keyed_state("add focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let shown = focus_visible(&focus, window).then(|| fade(look(cx).foreground, 0.06));
            text(gpui_kit::base::Button::new("add provider"), 400, 14., 20.)
                .track_focus(&focus)
                .accessibility_label("Add provider")
                .disabled(locked)
                .flex()
                .w_full()
                .min_h(px(48.))
                .items_center()
                .justify_start()
                .gap(px(12.))
                .px(px(self.inset(window, cx)))
                .text_color(secondary)
                .when_some(shown, |row, shown| row.bg(shown))
                .when(locked, |row| row.opacity(0.5))
                .when(!locked, |row| row.cursor_pointer().hover(move |row| row.bg(over)))
                .child(icon("plus", 16.))
                .child("Add provider")
                .on_click(cx.listener(|page, _, window, cx| page.add(window, cx)))
        });
        let pane = div().bg(ground).border_color(border).child(list).children(add);
        if beside { pane.flex_none().w(px(272.)).border_r_1().rounded_l(px(11.)) } else { pane.border_b_1().rounded_t(px(11.)) }.into_any_element()
    }

    fn inset(&self, window: &Window, cx: &App) -> f32 {
        if page_width(window, cx) >= 640. { 16. } else { 12. }
    }

    fn row(&mut self, at: usize, entry: &ProviderEntry, selected: bool, locked: bool, window: &mut Window, cx: &mut Context<Providers>) -> AnyElement {
        let key = status_key(&entry.id, &entry.default_account);
        let runs = runnable(entry);
        let held = runs.then(|| self.status(&entry.id, &entry.default_account, cx));
        let status = held.as_ref().and_then(|held| held.data(cx).cloned());
        let failure = self.failure(&key, held.as_ref(), cx);
        let (line, state) = row_status(entry, status.as_deref(), &failure);
        let dot = fill(health(state).1, 0.3, cx);
        let focus = self.rows.entry(entry.id.clone()).or_insert_with(|| cx.focus_handle()).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
        let (over, border, secondary) = (fade(look(cx).foreground, 0.06), fade(look(cx).border, 0.4), look(cx).text_secondary);
        let version = status.map(|status| status.version.clone()).filter(|version| !version.is_empty());
        let words = div()
            .min_w_0()
            .flex_1()
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .child(text(div(), 500, 14., 20.).min_w_0().truncate().child(entry.name.clone()))
                    .children(version.map(|version| quiet(version, cx).max_w(px(96.)).truncate())),
            )
            .child(
                text(div(), 400, 12., 16.)
                    .mt(px(2.))
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .text_color(secondary)
                    .child(div().mt(px(4.)).size(px(6.)).flex_none().rounded_full().bg(dot))
                    .child(div().min_w_0().line_clamp(2).child(line)),
            );
        let id = entry.id.clone();
        let pick = gpui_kit::base::Button::new(("provider", at))
            .data("provider", entry.id.clone())
            .track_focus(&focus.clone().tab_stop(selected))
            .accessibility_label(entry.name.clone())
            .data("provider", entry.id.clone())
            .relative()
            .flex()
            .min_w_0()
            .flex_1()
            .items_center()
            .justify_start()
            .gap(px(12.))
            .rounded(radius::MD)
            .cursor_pointer()
            .child(mark(entry, 20., cx))
            .child(words)
            .children(ring)
            .on_click(cx.listener(move |page, _, _, cx| page.pick(id.clone(), cx)));
        let (id, page) = (entry.id.clone(), cx.weak_entity());
        let switch = Switch::new(("enable", at), entry.enabled).name(format!("Enable {}", entry.name)).disabled(locked).on_change(move |enabled, _, cx| {
            let _ = page.update(cx, |page, cx| page.change(ProviderChange::Enable { id: id.clone(), enabled }, cx));
        });
        div()
            .id(("provider row", at))
            .role(Role::ListItem)
            .aria_selected(selected)
            .flex()
            // The line under it comes on top.
            .min_h(px(ROW + 1.))
            .when(at == 0, |row| row.rounded_tl(px(11.)).when(self.room < BESIDE, |row| row.rounded_tr(px(11.))))
            .items_center()
            .gap(px(12.))
            .px(px(self.inset(window, cx)))
            .py(px(12.))
            .border_b_1()
            .border_color(border)
            .when(selected, |row| row.bg(over))
            .child(pick)
            .child(switch)
            .into_any_element()
    }

    /// Why the last check failed: one the page asked for, or the first answer.
    fn failure(&self, key: &str, held: Option<&Held<ProviderStatus>>, cx: &App) -> String {
        let asked = self.checks.get(key).map(|check| check.failure.clone()).filter(|failure| !failure.is_empty());
        asked.or_else(|| held.and_then(|held| held.error(cx)).map(|error| error.to_string())).unwrap_or_default()
    }
}

fn locks(view: &ProvidersView, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let mut lines = Vec::new();
    if view.providers_locked {
        lines.push("The policy sets providers: which ones are on, the local agents and the failover are read-only.".to_string());
    }
    if view.agents_locked {
        lines.push("The policy sets agents: their accounts and variables are read-only.".into());
    }
    if !view.max_mode.is_empty() {
        lines.push(format!("The policy lets a session run in {} mode at most, so program paths and launch arguments are read-only. A switch after a limit keeps the mode.", view.max_mode));
    }
    let words = (!lines.is_empty()).then(|| lines.join(" "))?;
    let by = policy::managed_by(window, cx);
    Some(Alert::new("locks", Tone::Info).title("Set by policy").description(div().flex().flex_wrap().gap(px(4.)).child(words).children(by)).into_any_element())
}

impl Render for Providers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Providers>) -> impl IntoElement {
        let checks = maintenance::wanted(window, cx);
        self.checks_on = checks.0;
        self.repeat_checks(checks.1, window, cx);
        let (view, unread) = (self.view.data(cx).cloned(), self.view.error(cx).cloned());
        let offered = self.offered(cx);
        let installed = offered.iter().filter(|entry| entry.path.is_some()).count();
        let inset = self.inset(window, cx);
        let count = view.is_some().then(|| quiet(format!("{installed} of {} installed", offered.len()), cx));
        let refresh = Button::new("refresh all")
            .variant(Variant::Ghost)
            .size_of(Size::Sm)
            .icon("refresh-cw", 16.)
            .label("Refresh all")
            .gap(px(6.))
            .disabled(installed == 0)
            .on_click(cx.listener(|page, _, _, cx| page.check_all(cx)));
        let head = div()
            .flex()
            .flex_wrap()
            .min_h(px(28.))
            .items_center()
            .gap(px(8.))
            .px(px(inset))
            .child(titled(text(div(), 400, 16., 24.), "Providers", 2))
            .children(count)
            .child(div().flex_1())
            .child(refresh);
        let error = (!self.error.is_empty()).then(|| {
            let page = cx.weak_entity();
            let words = policy::linked("providers error", self.error.clone(), cx);
            Alert::new("not done", Tone::Danger).title("Not done").description(words).on_dismiss("Dismiss", move |_, cx| {
                let _ = page.update(cx, |page, cx| page.failed("", cx));
            })
        });
        let none = view.is_none() && unread.is_none();
        let unread = unread.map(|error| {
            let retry = small("retry", "Retry", Variant::Secondary).on_click(cx.listener(|page, _, _, cx| page.view.clone().update(cx, |view, cx| view.refetch(cx))));
            Alert::new("unread", Tone::Warning).role(Role::Alert).title("Could not read the providers").description(error).child(retry)
        });
        let reading = none.then(|| status("Reading the providers…").px(px(inset)).text_color(look(cx).text_secondary));
        let mut body: Vec<AnyElement> = vec![head.into_any_element()];
        body.extend(maintenance::fold(window, cx));
        body.push(generators::fold(window, cx));
        body.extend(error.map(IntoElement::into_any_element));
        body.extend(unread.map(IntoElement::into_any_element));
        body.extend(reading.map(IntoElement::into_any_element));
        body.push(self.usage.clone().into_any_element());
        if let Some(view) = &view {
            body.extend(locks(view, window, cx));
            body.extend(self.both(view, &offered, window, cx));
            let page = cx.weak_entity();
            let change = move |policy, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.change(ProviderChange::Failover { policy }, cx));
            };
            body.push(failover::settings(view, Rc::new(change), window, cx));
            body.extend(window.with_id("agent-preferences", |window| preferences::preferences(view.providers_locked || view.agents_locked, window, cx)));
        }
        let page = cx.weak_entity();
        let measure = gpui_kit::canvas(
            move |bounds, _, cx| {
                let _ = page.update(cx, |page, cx| {
                    let room = f32::from(bounds.size.width);
                    if (room >= BESIDE) != (page.room >= BESIDE) {
                        cx.notify();
                    }
                    page.room = room;
                });
            },
            |_, _, _, _| {},
        );
        let refresh = cx.listener(|page, event: &gpui_kit::KeyDownEvent, _, cx| {
            let keys = &event.keystroke;
            if keys.key != "r" || !keys.modifiers.secondary(cx) || keys.modifiers.number_of_modifiers() != 1 {
                return;
            }
            cx.stop_propagation();
            if let Some((entry, account)) = page.selected(cx).filter(|(entry, _)| runnable(entry)) {
                page.check(&entry.id, &account, false, cx);
            }
        });
        div()
            .id("providers")
            .data("owns", "providers")
            .role(Role::Region)
            .aria_label("Providers")
            .track_focus(&self.focus)
            .on_key_down(refresh)
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(16.))
            .child(measure.absolute().top_0().left_0().right_0().h(px(0.)))
            .children(body)
    }
}

impl Providers {
    /// The list and the detail of the one that is picked.
    fn both(&mut self, view: &ProvidersView, offered: &[ProviderEntry], window: &mut Window, cx: &mut Context<Providers>) -> Option<AnyElement> {
        let (entry, account) = self.selected(cx)?;
        if entry.id == "codex" {
            self.ask_chatgpt(&account, cx);
        }
        let runs = runnable(&entry);
        let held = runs.then(|| self.status(&entry.id, &account, cx));
        let key = status_key(&entry.id, &account);
        let locked = view.providers_locked || view.agents_locked;
        let beside = self.room >= BESIDE;
        // `providers.showAll` offers every agent, and local ACP commands with them.
        let all = offered.len() == view.providers.len();
        let list = self.list(offered, &entry.id, view.providers_locked, all, beside, window, cx);
        let shown = Shown {
            account: account.clone(),
            status: held.as_ref().and_then(|held| held.data(cx).cloned()),
            checking: held.as_ref().is_some_and(|held| held.read(cx).loading) || self.checks.get(&key).is_some_and(|check| check.running > 0),
            failure: self.failure(&key, held.as_ref(), cx),
            providers_locked: view.providers_locked,
            agents_locked: view.agents_locked,
            session: self.linked.as_ref().and_then(|linked| linked.data(cx)).map(|now| session_link(now)),
            entry,
        };
        let detail = window.with_id(SharedString::from(shown.entry.id.clone()), |window| {
            let own = self.own(&shown.entry, &account, locked, !view.max_mode.is_empty(), window, cx);
            self.detail(&shown, own, window, cx)
        });
        let (border, ground) = (fade(look(cx).border, 0.6), look(cx).surface);
        let both = div()
            .rounded(radius::XL)
            .border_1()
            .border_color(border)
            .bg(ground)
            .when(beside, |both| both.flex())
            .child(list)
            .child(div().min_w_0().when(beside, |detail| detail.flex_1()).child(detail));
        Some(both.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_host::providers::Model;

    #[test]
    fn a_check_without_a_session_keeps_the_models_it_cannot_see() {
        let with = |names: &[&str]| ProviderStatus { models: names.iter().map(|name| Model { id: name.to_string(), ..Model::default() }).collect(), ..ProviderStatus::default() };
        let before = with(&["a", "b"]);
        assert_eq!(kept_models(Some(&before), with(&[]), ModelSource::Session).models.len(), 2);
        assert_eq!(kept_models(Some(&before), with(&["c"]), ModelSource::Session).models.len(), 1);
        assert_eq!(kept_models(Some(&before), with(&[]), ModelSource::Codex).models.len(), 0);
        assert_eq!(kept_models(None, with(&[]), ModelSource::Session).models.len(), 0);
    }
}
