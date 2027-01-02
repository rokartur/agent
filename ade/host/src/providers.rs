//! Settings → Providers: every agent the window can run, whether it is installed and signed in, its accounts, models
//! and limits, and what a session does when its account's limit is used up (T3-081…T3-092). The window never logs in
//! by itself: sign-in and sign-out run the agent's own CLI in an app terminal, and a status comes only from commands
//! that print no secret. Models come from the agents, never from a list here.
//!
//! Integration (main thread): `mod providers;`, `.manage(providers::Probes::default())`, the commands in `commands.rs`
//! and their `allow-*` entries in `capabilities/default.json`; see `plans/ade-t3-evidence/providers.md`.

mod accounts;
mod catalog;

pub(crate) fn gateway_cli() -> Option<std::path::PathBuf> {
    catalog::locate("agent").filter(|p| p.is_absolute())
}
pub mod chatgpt;
pub(crate) mod config;
pub mod copilot;
pub mod defaults;
mod failover;
pub mod maintenance;
pub(crate) mod models;
pub mod recovery;
pub(crate) use failover::{follow_codex_login, remember_prior_limit};
pub mod acp_login;
pub mod antigravity;
pub mod antigravity_auth;
pub mod fx;
pub mod grok;
pub mod history;
pub mod muse;
pub mod opencode;
pub mod pi;
pub(crate) mod probe;
pub(crate) use probe::credit_target;
pub mod profile;
pub mod registry;
pub mod setup;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use crate::shell::{AppHandle, State};
use ade_core::event::Limits;
use ade_core::store::{self, Store};
use serde::{Deserialize, Serialize};

/// How long a provider's status is shown before the page asks again; "Refresh provider status" asks at once.
const FRESH_MS: u64 = 5 * 60 * 1000;

/// What the window remembers between commands: the last status of each provider and account, the probes running now,
/// the limits it saw of each account, and the limits records whose failover already ran.
#[derive(Default)]
pub struct Probes {
    statuses: Mutex<HashMap<(String, String), ProviderStatus>>,
    /// A second probe of the same provider and account waits on the first: its receiver closes when the first ends.
    running: Mutex<HashMap<(String, String), async_channel::Receiver<()>>>,
    /// The limits each account of an agent last reported, by agent name and account, with when they were seen.
    limits: Mutex<HashMap<(String, String), (Limits, u64)>>,
    /// The `seq` of the limits record each session's failover last acted on, so one record switches at most once.
    handled: Mutex<HashMap<String, u64>>,
}

impl Probes {
    /// The settings changed elsewhere: the next look at the page asks each provider again.
    pub(crate) fn forget(&self) {
        self.statuses.lock().unwrap().clear();
    }
}

/// Everything the providers page lists, from settings and `PATH` alone: no process runs.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ProvidersView {
    pub providers: Vec<ProviderEntry>,
    pub failover: FailoverPolicy,
    /// `policy.json` sets `providers`: which providers are on, the custom agents and the failover are read-only.
    pub providers_locked: bool,
    /// `policy.json` sets `agents`: the accounts and the agents' variables are read-only.
    pub agents_locked: bool,
    /// The loosest permission mode `policy.json` lets a session run in; empty when it sets none.
    pub max_mode: String,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ProviderEntry {
    pub accent: String,
    pub project_enabled: std::collections::BTreeMap<String, bool>,
    /// T3's driver id where T3 has the provider (`codex`, `claudeAgent`, `kiro`, ...), else one of ADE's own.
    pub id: String,
    pub name: String,
    /// T3's driver for the same provider, when T3 has one.
    pub t3: Option<String>,
    /// Added on this page as a local ACP command.
    pub custom: bool,
    /// The window offers it: Agent and Antigravity. The others stay listed for the threads they began and for
    /// `providers.showAll`, which offers every one.
    pub offered: bool,
    pub run: RunPath,
    /// The command line a session of the provider starts with, as `start_session` and `switch_agent` take it: the
    /// agent's settings and account apply when it starts.
    pub command: Vec<String>,
    /// What then runs, with the command and arguments the agent's settings add.
    pub runs: Vec<String>,
    /// The program looked up on `PATH`.
    pub program: String,
    /// Where `program` is; None when it is not installed.
    pub path: Option<String>,
    /// How to install it, as a line to run in a terminal; empty when there is none to offer.
    pub install: String,
    pub enabled: bool,
    /// The agent keeps one login per config directory (`CODEX_HOME`, `CLAUDE_CONFIG_DIR`), so it can have accounts.
    pub accounts_supported: bool,
    /// The accounts in failover order.
    pub accounts: Vec<String>,
    /// The account new sessions start under; empty for the agent's own config directory.
    pub default_account: String,
    pub can_login: bool,
    pub can_logout: bool,
    /// The ways to sign in beside the default one, such as Claude's `console` or Codex's `device`.
    pub login_methods: Vec<String>,
    pub models: ModelSource,
    /// The variables the agent's settings add, without their values.
    pub env: Vec<EnvVar>,
    /// What the window cannot do with this provider, and why; empty when it does everything.
    pub note: String,
}

/// How the window runs a provider's agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RunPath {
    /// Codex's app-server, through ADE's Codex adapter.
    Codex,
    /// The Agent Client Protocol over stdio.
    Acp,
    /// Copilot's own server, through ADE's Copilot adapter.
    Copilot,
    /// The agent's own terminal UI in an app terminal.
    Terminal,
    /// An Agent CLI session server the window attaches to.
    AgentServe,
}

/// Where a provider's models come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelSource {
    /// `model/list` of `codex app-server`.
    Codex,
    /// `models.list` of Copilot's server.
    Copilot,
    /// `fx models --json`.
    Fx,
    /// `kiro-cli chat --list-models --format json`, once signed in.
    Kiro,
    /// The pickers of a session: "Load models" starts the agent once to read them.
    Session,
    /// `/model` of an Agent CLI session.
    AgentCli,
    /// The agent picks its model itself, in its own terminal.
    None,
}

/// A variable the agent's settings add. Its value never leaves Rust, as on the settings page.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct EnvVar {
    pub name: String,
    /// Where the value comes from: `keychain`, `1password`, or `value` for one written in `settings.json`.
    pub source: String,
    /// The name says it holds a secret, so a new value must be a `keychain:` or `op://` reference.
    pub secret: bool,
}

/// What a probe of one provider and account found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ProviderStatus {
    pub id: String,
    pub account: String,
    /// When the probe ran, in milliseconds since the Unix epoch.
    pub checked_at: u64,
    pub health: Health,
    /// One line for the list, such as "Signed in as dev@example.com" or "Not installed".
    pub headline: String,
    pub version: String,
    pub auth: Auth,
    pub models: Vec<Model>,
    pub limits: Option<Limits>,
    /// Each step of the probe and how it went, redacted, for "Copy diagnostics".
    pub steps: Vec<Step>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    #[default]
    Unknown,
    Ready,
    Warning,
    Error,
    Disabled,
    Missing,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct Auth {
    pub state: AuthState,
    /// How it is signed in, such as `ChatGPT` or `API key`.
    pub method: String,
    pub email: String,
    pub plan: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
    /// The agent has no command that tells without a session, or it did not answer.
    #[default]
    Unknown,
    SignedIn,
    SignedOut,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    pub default: bool,
    /// The reasoning efforts the model takes, and the one it runs when none is picked.
    pub efforts: Vec<String>,
    pub default_effort: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Step {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

/// The changes the page can make; each is checked here against the catalog, the settings and `policy.json`.
#[derive(Clone, Debug, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProviderChange {
    Enable {
        id: String,
        enabled: bool,
    },
    AddAccount {
        id: String,
        name: String,
    },
    RemoveAccount {
        id: String,
        name: String,
    },
    DefaultAccount {
        id: String,
        name: String,
    },
    MoveAccount {
        id: String,
        name: String,
        to: u32,
    },
    /// A local ACP command: a program and its literal arguments, run without a shell.
    AddCustom {
        name: String,
        command: Vec<String>,
    },
    RemoveCustom {
        name: String,
    },
    Failover {
        policy: FailoverPolicy,
    },
    SetEnv {
        id: String,
        name: String,
        value: String,
    },
    RemoveEnv {
        id: String,
        name: String,
    },
    /// Takes a built-in provider's own settings away. Its accounts and their logins stay.
    Reset {
        id: String,
    },
}

/// What a session does when its account reports a used-up limit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct FailoverPolicy {
    pub mode: FailoverMode,
    pub when_all_limited: AllLimited,
    /// After an automatic switch, send the prompt the limit stopped once more.
    pub resume: bool,
    /// The provider, by id, a session goes to when every account is limited and `when_all_limited` is `fallback`.
    pub fallback: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FailoverMode {
    /// The banner shows the limit; the user picks what to do.
    Off,
    /// The banner offers the next account.
    #[default]
    Ask,
    /// The session moves to the next account once its turn has ended.
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum AllLimited {
    /// Wait for the earliest reset.
    #[default]
    Wait,
    /// Do nothing more.
    Stop,
    /// Hand the session to the fallback agent.
    Fallback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum AuthAction {
    Login,
    Logout,
}

/// A command for an app terminal: the agent's own CLI, with the account's config directory set. It holds no secret.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct TerminalCommand {
    pub command: Vec<String>,
    pub title: String,
    /// What to do in the terminal.
    pub hint: String,
}

/// A session's usage limits and what its failover would do now.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct SessionLimits {
    pub session: String,
    /// The agent's name, as `agents::KNOWN` or the command's program names it.
    pub agent: String,
    /// The account the session runs under; empty for the agent's own config directory.
    pub account: String,
    /// An Agent CLI session: the CLI switches its accounts itself, through `/account`.
    pub agent_cli: bool,
    /// The session runs `agent serve`, so `/account`, `/model` and `/usage` reach its CLI through `session_action`.
    pub slash_commands: bool,
    pub accounts_supported: bool,
    /// Codex runs on the account's separate ChatGPT connection: no speed tiers and no limit windows, which only
    /// ChatGPT shows.
    pub chatgpt: bool,
    /// The session's latest limits record and its `seq`.
    pub limits: Option<Limits>,
    pub seq: u64,
    /// When the tightest window resets, in seconds since the Unix epoch; 0 when unknown.
    pub resets_at: u64,
    pub running: bool,
    /// The agent's accounts in failover order, with the limits the window last saw of each.
    pub accounts: Vec<AccountLimits>,
    pub policy: FailoverPolicy,
    pub suggestion: Suggestion,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct AccountLimits {
    pub name: String,
    pub current: bool,
    /// The limits the window last saw of the account: the session's own for the current one, else a probe's.
    pub limits: Option<Limits>,
    /// A used-up limit keeps the account out of the rotation until it resets.
    pub limited: bool,
    /// When that limit resets, in seconds since the Unix epoch; 0 when unknown.
    pub resets_at: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Suggestion {
    SwitchModel {
        model: String,
    },
    None,
    SwitchAccount {
        account: String,
    },
    /// Every account is limited: the earliest reset, in seconds since the Unix epoch, 0 when unknown.
    Wait {
        until: u64,
    },
    SwitchAgent {
        name: String,
        command: Vec<String>,
    },
    Stop,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct FailoverOutcome {
    pub done: Done,
    /// The prompt the limit stopped, for the window to send once more right after the switch: the policy resumes, its
    /// turn did nothing that a second run could repeat, and the session has no new draft.
    pub resend: Option<Resend>,
    /// The prompt the limit stopped, sent once more only when the user confirms it: the policy resumes, but its turn
    /// already acted or a new draft waits.
    pub confirm: Option<Resend>,
    pub limits: SessionLimits,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Done {
    SwitchedModel { model: String },
    Nothing { reason: String },
    SwitchedAccount { from: String, to: String },
    SwitchedAgent { name: String },
}

/// The prompt a usage limit stopped before its turn ended well.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Resend {
    pub text: String,
    pub attachments: Vec<String>,
    /// What its turn did before the limit stopped it that sending the prompt again may do twice, as the thread shows
    /// it: a tool that may change something, a written file, a task. Empty when the turn only answered, read or searched.
    pub actions: Vec<String>,
    /// The session has a new draft. Sending the prompt again leaves it as it is, but the user decides which goes first.
    pub draft: bool,
}

/// An existing conversation remains readable after its provider is turned off. Apply the same restriction
/// to new turns from the composer, peers and clients, even if a process was already warm.
pub(crate) fn require_enabled(store: &Store, command: &[String], project: &str) -> Result<(), String> {
    let config = config::read(store);
    if store.policy.allowed_drivers.is_some() {
        let catalog = catalog::all(&config.custom);
        // Match the exact catalog command before reading project overrides. A custom
        // entry with identical arguments must not reclassify a built-in driver.
        let driver = catalog.iter().find(|provider| {
            if ade_core::agents::copilot::same_agent(&provider.command, command) {
                return true;
            }
            if provider.id != "agent-serve" || !command.starts_with(&provider.command) {
                return false;
            }
            let mut args = command[provider.command.len()..].iter();
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--no-session" => {}
                    "--on" if args.next().is_some_and(|host| !host.is_empty() && !host.starts_with('-')) => {}
                    _ => return false,
                }
            }
            true
        });
        if !driver.is_some_and(|provider| catalog::permitted(store, provider)) {
            return Err(format!("{} does not allow this provider. Choose a permitted agent.", store.policy.owner()));
        }
    }
    if !store.locked(&["providers"])
        && let Some(entry) = config.custom.iter().find(|c| c.command == command && c.registry.is_none())
        && let Some(enabled) = entry.instance.projects.get(project)
    {
        return if *enabled { Ok(()) } else { Err(format!("{} is disabled for this project. Check Settings → Providers.", entry.name)) };
    }
    if config.disabled.is_empty() {
        return Ok(());
    }
    for provider in catalog::all(&config.custom) {
        let same = ade_core::agents::copilot::same_agent(&provider.command, command) || (provider.id == "agent-serve" && ade_core::agents::attaches(command));
        if same && config.disabled.contains(&provider.id) {
            return Err(format!("{} is disabled. Enable it in Settings → Providers or choose another agent. Your draft is unchanged.", provider.name));
        }
    }
    Ok(())
}

/// The providers page: the catalog with what settings and `PATH` say of each.
#[tauri::command]
pub fn providers_view(store: State<Mutex<Store>>) -> ProvidersView {
    catalog::view(&store.lock().unwrap())
}

/// The status of provider `id` under `account` (empty: the agent's own config directory), from the last probe when it
/// is fresh and `refresh` is false. `load_models` lets an ACP agent start once to list its models: it always probes,
/// as a fresh status from a probe that did not start the agent has no models to give.
#[tauri::command]
pub async fn provider_status(app: AppHandle, id: String, account: String, refresh: bool, load_models: bool) -> Result<ProviderStatus, String> {
    let key = (id.clone(), account.clone());
    let probes = app.state::<Probes>();
    let refresh = refresh || load_models;
    let unproven = |app: &AppHandle| (id == "antigravity").then(|| antigravity_auth::unproven(&app.state::<Mutex<Store>>().lock().unwrap(), &account)).flatten();
    let started = loop {
        if let Some(status) = probes.statuses.lock().unwrap().get(&key).filter(|status| !refresh && store::now_ms().saturating_sub(status.checked_at) < FRESH_MS) {
            return Ok(status.clone());
        }
        let running = {
            let mut running = probes.running.lock().unwrap();
            match running.get(&key) {
                Some(waiting) => Err(waiting.clone()),
                None => {
                    let (started, waiting) = async_channel::bounded::<()>(1);
                    running.insert(key.clone(), waiting);
                    Ok(started)
                }
            }
        };
        match running {
            Ok(started) => break started,
            // The probe already running answers this one too, and a refresh asked during it gets its fresh result. One
            // that came back without models does not answer `load_models`: the loop starts a probe that loads them.
            Err(waiting) => {
                let _ = waiting.recv().await;
                // Models it loaded while a sign-in is still unproven came from the sign-in before that one.
                let outdated = load_models && unproven(&app).is_some();
                if let Some(status) = probes.statuses.lock().unwrap().get(&key).filter(|status| !load_models || !status.models.is_empty() && !outdated) {
                    return Ok(status.clone());
                }
            }
        }
    };
    let checks = maintenance::checks(&app.state::<Mutex<Store>>().lock().unwrap());
    let update = if checks && refresh && id.starts_with("custom:") { registry::refresh(&app, &id).await.err() } else { None };
    let sign_in = unproven(&app);
    let target = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        probe::target(&store, &id, &account)
    };
    let mut status = match target {
        Ok(target) => probe::status(target, load_models).await,
        Err(error) => Err(error),
    };
    if let (Ok(status), Some(detail)) = (&mut status, update) {
        status.steps.push(Step { name: "Registry update".into(), ok: false, detail });
        if status.health == Health::Ready {
            status.health = Health::Warning
        }
    }
    if id == "antigravity" {
        // A sign-in that finished since the last check joins Agent CLI's accounts.
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        if status.as_ref().is_ok_and(|status| status.steps.iter().any(|step| step.name == "Models" && step.ok)) {
            antigravity_auth::verified(&store, &account, sign_in.as_deref());
        }
        antigravity_auth::sync(&store);
    }
    if let Ok(status) = &status {
        probes.statuses.lock().unwrap().insert(key.clone(), status.clone());
        if let (Some(limits), Some(agent)) = (&status.limits, catalog::agent_name(&id)) {
            probes.limits.lock().unwrap().insert((agent.to_string(), account.clone()), (limits.clone(), status.checked_at));
        }
    }
    probes.running.lock().unwrap().remove(&key);
    drop(started);
    status
}

/// Makes `change` in `settings.json` and returns the page as it is then.
#[tauri::command]
pub fn provider_change(store: State<Mutex<Store>>, probes: State<Probes>, change: ProviderChange) -> Result<ProvidersView, String> {
    let mut store = store.lock().unwrap();
    let forgotten = accounts::apply(&mut store, change)?;
    if let Some(id) = forgotten {
        probes.statuses.lock().unwrap().retain(|(probed, _), _| *probed != id);
    }
    antigravity_auth::sync(&store);
    Ok(catalog::view(&store))
}

/// The terminal command that signs `account` of provider `id` in or out with the agent's own CLI; `method` picks
/// another way to sign in, one of the entry's `login_methods`.
#[tauri::command]
pub fn provider_auth_command(
    store: State<Mutex<Store>>,
    sessions: State<crate::ipc::Sessions>,
    probes: State<Probes>,
    id: String,
    account: String,
    action: AuthAction,
    method: Option<String>,
) -> Result<TerminalCommand, String> {
    let store = store.lock().unwrap();
    let command = accounts::auth_command(&store, &id, &account, action, method.as_deref())?;
    if id == "cursor" {
        sessions.stop_grok(&store, &account)?;
    }
    if id == "antigravity" {
        // The first sign-in makes the profile: Agent's threads run on it from now on too.
        antigravity_auth::sync(&store);
    }
    // The login changes under the probe: the next status asks again.
    probes.statuses.lock().unwrap().remove(&(id, account));
    Ok(command)
}

/// Session `id`'s usage limits, the agent's accounts and what its failover would do now.
#[tauri::command]
pub fn session_limits(app: AppHandle, id: String) -> Result<SessionLimits, String> {
    failover::limits(&app, &id)
}

/// Runs the failover policy for session `id`'s limits record `seq`: once per record, only in `auto` mode and only
/// while no turn runs. In `ask` mode it only says what it would do.
#[tauri::command]
pub async fn session_failover(app: AppHandle, id: String, seq: u64, requested_model: Option<String>) -> Result<FailoverOutcome, String> {
    failover::run(&app, &id, seq, requested_model.as_deref()).await
}

/// Moves session `id` to `account` of its agent from its next start, as switching agents does: refused while a turn
/// runs; after a prompt the next one carries the history.
#[tauri::command]
pub fn session_switch_account(app: AppHandle, id: String, account: String) -> Result<(), String> {
    failover::switch_account(&app, &id, &account)
}

/// How long the slowest step of a probe may take before it is stopped.
pub(crate) const PROBE_LIMIT: Duration = Duration::from_secs(20);
