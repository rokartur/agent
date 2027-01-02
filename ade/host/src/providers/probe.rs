//! A provider's status as the page shows it: whether its program is on `PATH`, its version, whether it is signed in,
//! its models and its limits. Each comes from a command that prints no secret, run without a terminal under the
//! account's config directory and the agent's variables, with no secret reference read: `--version`, Codex's
//! `account/read`, `model/list` and `account/rateLimits/read`, Copilot's own server, `claude auth status --json`, `kiro-cli whoami`,
//! `fx status --json` and `fx models --json`. Only "Load models" starts an ACP agent, which reads its secrets then.

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::process::Stdio;
use std::sync::mpsc;
use std::task::Poll;
use std::time::{Duration, Instant};

use ade_core::agents::{self, Launch, attach, codex, copilot};
use ade_core::event::Choice;
use ade_core::log::redact;
use ade_core::store::{self, Store};
use serde_json::Value;

use super::catalog::{self, Provider, SignIn};
use super::{Auth, AuthState, Health, Model, ModelSource, PROBE_LIMIT, ProviderStatus, RunPath, Step, accounts, config};

/// How long `--version` and a status command may take: an agent that waits on input is stopped then.
const COMMAND_LIMIT: Duration = Duration::from_secs(15);
/// The most of a command's output a probe reads.
const OUTPUT_LIMIT: u64 = 1 << 20;
/// Kiro signs in with this variable instead of a login.
const KIRO_API_KEY: &str = "KIRO_API_KEY";

/// What a probe runs: a provider, as a session of it would start under one account.
pub(super) struct Target {
    provider: Provider,
    /// The command line a new session starts, with the agent's settings.
    command: Vec<String>,
    /// The session's variables as the settings write them: a secret reference is not read yet.
    env: Vec<(String, String)>,
    account: String,
    /// The account's config directory, made when it is missing.
    home: Option<PathBuf>,
    disabled: bool,
    catalog: bool,
    managed_chatgpt: bool,
    antigravity_auth: Option<Result<String, String>>,
}

/// Provider `id` under `account`, empty for the agent's own config directory: the account must be one of its list.
pub(super) fn target(store: &Store, id: &str, account: &str) -> Result<Target, String> {
    let provider = catalog::find(store, id)?;
    let settings = store.settings(None);
    let listed = provider.known.and_then(|known| settings.agents.get(known.name)).is_some_and(|own| own.accounts.iter().any(|name| name == account));
    if !account.is_empty() && (provider.home().is_empty() || !listed) {
        return Err(format!("{} has no account {account}.", provider.name));
    }
    let (mut command, mut launch) = agents::launch(&settings, &provider.command, Some(account), &store.accounts());
    if let Some(known) = provider.known {
        super::profile::apply(store, known.name, account, &mut command, &mut launch.env);
    }
    if provider.custom {
        super::acp_login::configure(store, &provider.command, &mut launch)?;
        command = super::registry::resolve(store, &command)?;
    }
    if id == "muse" && !config::read(store).disabled.contains(&provider.id) {
        command = super::muse::launch(store, &command, &mut launch, true)?;
    }
    if id == "pi" && !config::read(store).disabled.contains(&provider.id) {
        launch.env.retain(|(name, _)| !matches!(name.as_str(), "NODE_OPTIONS" | "NODE_PATH"));
        command = super::pi::launch(store, &command)?;
    }
    if id == "cursor" && !config::read(store).disabled.contains(&provider.id) {
        command = super::grok::launch(store, account, &mut launch)?;
    }
    if id == "opencode"
        && !config::read(store).disabled.contains(&provider.id)
        && let Some(server) = super::opencode::launch(store, &Default::default(), &mut launch)?
    {
        command = server;
    }
    if id == "antigravity" {
        super::antigravity::resolve(store, &mut command);
        super::antigravity_auth::apply(store, account, &mut command, &mut launch);
    }
    let home = provider.known.filter(|_| !account.is_empty()).map(|known| agents::account_dir(&store.accounts(), known.name, account));
    let disabled = config::read(store).disabled.contains(&provider.id);
    Ok(Target {
        managed_chatgpt: id == "codex" && super::chatgpt::active(store, account),
        provider,
        command,
        antigravity_auth: launch.antigravity_auth,
        env: launch.env,
        account: account.to_string(),
        home,
        disabled,
        catalog: super::maintenance::checks(store),
    })
}

/// Probes `target`. Every step is in the status, redacted, whether it worked or not; a provider turned off runs nothing.
pub(super) async fn status(target: Target, load_models: bool) -> Result<ProviderStatus, String> {
    let mut probe = crate::shell::task::spawn_blocking(move || {
        let mut probe = Probe::new(target);
        probe.check();
        probe
    })
    .await
    .map_err(|error| format!("The provider check stopped: {error}"))?;
    probe.codex().await;
    probe.copilot().await;
    if load_models && probe.target.catalog {
        probe.session_models().await;
    }
    Ok(probe.finish())
}

/// A probe on its way: the status it builds and what its next steps need.
struct Probe {
    target: Target,
    status: ProviderStatus,
    /// The program a session runs is on `PATH`.
    installed: bool,
    /// The CLI the status commands run: the program a session runs, or the one beside it that signs in.
    cli: Option<PathBuf>,
    /// The program called `agent` on `PATH` is not Agent CLI.
    foreign: bool,
    /// The agent's variables without its secret references, for the status commands.
    env: Vec<(String, String)>,
    /// How many secret references `env` leaves out.
    references: usize,
    /// The agent tells of its sign-in only once a session starts, and none has yet.
    unchecked: bool,
    /// The model `fx status` names as fx's default.
    fx_default: String,
}

impl Probe {
    fn new(target: Target) -> Probe {
        let env: Vec<(String, String)> = target.env.iter().filter(|(_, value)| config::reference(value).is_none()).cloned().collect();
        let references = target.env.len() - env.len();
        let status = ProviderStatus { id: target.provider.id.clone(), account: target.account.clone(), checked_at: store::now_ms(), ..ProviderStatus::default() };
        Probe { target, status, installed: false, cli: None, foreign: false, env, references, unchecked: false, fx_default: String::new() }
    }

    /// The steps that run commands and wait for them: `PATH`, the version, the sign-in and the CLI's models.
    fn check(&mut self) {
        if self.target.disabled {
            return;
        }
        if let Some(home) = self.target.home.clone()
            && let Err(error) = accounts::ensure_dir(&home)
        {
            self.step("Account", false, &error);
            return;
        }
        self.locate();
        self.version();
        self.sign_in();
        if self.target.catalog {
            self.cli_models();
        }
    }

    fn step(&mut self, name: &str, ok: bool, detail: &str) {
        self.status.steps.push(Step { name: name.to_string(), ok, detail: redact(&config::tilde(detail)) });
    }

    fn run(&self, args: &[&str]) -> Result<Ran, String> {
        let cli = self.cli.as_deref().ok_or("The agent's CLI is not installed.")?;
        run(cli, args, &self.env, COMMAND_LIMIT)
    }

    /// The program a session runs, and the CLI that signs in when it is another one, such as Claude Code's `claude`
    /// beside its ACP bridge.
    fn locate(&mut self) {
        let program = catalog::program_of(&self.target.command).to_string();
        let Some(found) = catalog::locate(&program) else {
            self.step("Program", false, &format!("{program} is not on PATH."));
            return;
        };
        self.installed = true;
        self.step("Program", true, &found.to_string_lossy());
        if self.target.provider.id == "opencode" && self.target.command.get(1).is_some_and(|s| s.ends_with("ade-opencode.mjs")) && self.target.command.get(3).is_some_and(|s| !s.is_empty()) {
            self.step("Connection", true, "External server configured. Its version is checked when a session connects.");
            return;
        }
        // A local ACP command has no CLI of its own to ask.
        if matches!(self.target.provider.id.as_str(), "kiro" | "fx") {
            self.cli = Some(found);
            return;
        }
        if self.target.provider.id == "muse" {
            // The read-only bridge probes models. MSP has no sign-in status.
            let cli = self.target.command.get(2).and_then(|path| catalog::locate(path));
            self.installed = cli.is_some();
            self.step("Muse Code", self.installed, if self.installed { "Refresh models to check the connection. Sign in with muse login." } else { "Install Muse Code or set its binary path." });
            return;
        }
        if self.target.provider.id == "pi" {
            self.cli = self.target.command.get(2).and_then(|path| catalog::locate(path));
            if self.cli.is_none() {
                self.step("CLI", false, "Install Pi or choose its binary path.");
            }
            return;
        }
        let Some(cli) = self.target.provider.login.first().cloned() else { return };
        if Path::new(&program).file_name() == Some(OsStr::new(&cli)) {
            self.cli = Some(found);
            return;
        }
        match catalog::locate(&cli) {
            Some(path) => {
                self.step("CLI", true, &path.to_string_lossy());
                self.cli = Some(path);
            }
            None => self.step("CLI", false, &format!("{cli} is not on PATH: signing in and the status need it.")),
        }
    }

    fn version(&mut self) {
        // Codex's `initialize` and Copilot's `status.get` name their version.
        if self.cli.is_none() || self.target.provider.sign_in == SignIn::Codex || copilot::speaks(&self.target.command) {
            return;
        }
        let ran = match self.run(&["--version"]) {
            Ok(ran) if ran.ok() => ran,
            Ok(ran) => return self.step("Version", false, &format!("--version exited with {}: {}", ran.exit(), ran.said())),
            Err(error) => return self.step("Version", false, &error),
        };
        if matches!(self.target.provider.id.as_str(), "agent" | "agent-serve") && !ran.stdout.trim_start().starts_with("agent ") {
            self.foreign = true;
            return self.step("Version", false, &format!("The agent on PATH is another program: {}", ran.said()));
        }
        self.status.version = version_in(&format!("{}\n{}", ran.stdout, ran.stderr));
        if self.target.provider.id == "fx" && !super::fx::supports(&self.status.version, 13) {
            self.foreign = true;
            return self.step("Version", false, "fx requires version 0.0.13 or later.");
        }
        if self.target.provider.id == "pi" && !super::pi::supported(&self.status.version) {
            self.foreign = true;
            return self.step("Version", false, "Pi requires version 0.84.3 or later.");
        }
        if self.target.provider.id == "cursor" && !super::grok::supported(&self.status.version) {
            self.foreign = true;
            return self.step("Version", false, "Grok Build requires Node.js 22.13 or later.");
        }
        let detail = if self.status.version.is_empty() { ran.said() } else { self.status.version.clone() };
        self.step("Version", true, &detail);
    }

    fn sign_in(&mut self) {
        if self.cli.is_none() || self.foreign {
            return;
        }
        if let Some(Ok(method)) = &self.target.antigravity_auth
            && let root = self.target.env.iter().find(|(name, _)| name == "GEMINI_HOME").map(|(_, root)| PathBuf::from(root))
            && (super::antigravity_auth::personal(method) || root.as_ref().is_some_and(|root| super::antigravity_auth::refused(root, method)))
        {
            // As in T3 Code: without a sign-in in the profile, the account is not checked rather than signed out.
            if super::antigravity_auth::personal(method) && root.is_some_and(|root| super::antigravity_auth::signed_in(&root)) {
                return self.signed(Ok(Auth { state: AuthState::SignedIn, method: "Google account".into(), ..Auth::default() }), "");
            }
            self.unchecked = true;
            return;
        }
        let mut help = String::new();
        let read = match self.target.provider.sign_in {
            SignIn::Claude => self.run(&["auth", "status", "--json"]).and_then(|ran| claude_auth(&ran)),
            SignIn::Kiro => {
                let key = |value: &str| !value.trim().is_empty();
                let api_key = self.target.env.iter().any(|(name, value)| name == KIRO_API_KEY && key(value)) || std::env::var(KIRO_API_KEY).is_ok_and(|value| key(&value));
                self.run(&["whoami", "--format", "json"]).and_then(|ran| kiro_auth(&ran, api_key))
            }
            SignIn::Fx => self.run(&["status", "--json"]).and_then(|ran| fx_status(&ran)).map(|fx| {
                (self.fx_default, help) = (fx.model, fx.help);
                fx.auth
            }),
            SignIn::Saved => Ok(crate::tool_settings::saved_sign_in()),
            SignIn::Codex | SignIn::Copilot | SignIn::Unknown => return,
        };
        self.signed(read, &help);
    }

    /// Keeps the sign-in `read` found. Signed out without the secret references a session reads, the agent may yet
    /// sign in with them: that stays unknown.
    fn signed(&mut self, read: Result<Auth, String>, help: &str) {
        let auth = match read {
            Ok(auth) => auth,
            Err(error) => return self.step("Sign-in", false, &error),
        };
        if auth.state == AuthState::SignedOut && self.references > 0 {
            let detail = format!("not signed in without the {} secret references a session reads at its start", self.references);
            return self.step("Sign-in", true, &detail);
        }
        let detail = match auth.state {
            AuthState::SignedIn if auth.method.is_empty() => "signed in".to_string(),
            AuthState::SignedIn => format!("signed in with {}", auth.method),
            AuthState::SignedOut if help.is_empty() => "not signed in".to_string(),
            AuthState::SignedOut => format!("not signed in: {help}"),
            AuthState::Unknown => "the agent did not say".to_string(),
        };
        // The email stays out of the steps, which "Copy diagnostics" copies.
        self.step("Sign-in", auth.state != AuthState::SignedOut, &detail);
        self.status.auth = auth;
    }

    fn cli_models(&mut self) {
        if self.cli.is_none() || self.foreign {
            return;
        }
        if self.target.provider.models == ModelSource::Fx
            && let Some(bin) = self.cli.as_deref()
        {
            let (models, hints) = super::fx::catalogue(bin, &self.env);
            for (provider, hint) in hints {
                self.step(&provider, true, &hint);
            }
            if !models.is_empty() {
                self.listed(Ok(models));
                return;
            }
        }
        let listed = match self.target.provider.models {
            ModelSource::Fx => self.run(&["models", "--json"]).and_then(|ran| {
                if !ran.ok() {
                    return Err(format!("fx models exited with {}: {}", ran.exit(), ran.said()));
                }
                fx_models(&ran.stdout, &self.fx_default).ok_or_else(|| format!("fx models printed no list: {}", ran.said()))
            }),
            // Signed out, `--list-models` starts a browser login instead.
            ModelSource::Kiro if self.status.auth.state == AuthState::SignedIn => self.run(&["chat", "--list-models", "--format", "json"]).and_then(|ran| {
                if !ran.ok() {
                    return Err(format!("kiro-cli --list-models exited with {}: {}", ran.exit(), ran.said()));
                }
                kiro_models(&ran.stdout).ok_or_else(|| format!("kiro-cli printed no model list: {}", ran.said()))
            }),
            _ => return,
        };
        self.listed(listed);
    }

    fn listed(&mut self, listed: Result<Vec<Model>, String>) {
        match listed {
            Ok(models) => {
                self.step("Models", true, &format!("{} models", models.len()));
                self.status.models = models;
            }
            Err(error) => self.step("Models", false, &error),
        }
    }

    /// Codex's `app-server`, started under the account's `CODEX_HOME`: its version, account, models and limits.
    async fn codex(&mut self) {
        if !self.installed || self.target.provider.sign_in != SignIn::Codex {
            return;
        }
        let command = match (agents::speaks_codex(&self.target.command), &self.cli) {
            (true, _) => self.target.command.clone(),
            (false, Some(cli)) => vec![cli.to_string_lossy().into_owned(), "app-server".to_string()],
            (false, None) => return self.step("Start", false, "codex is not on PATH."),
        };
        let launch = Launch { codex_chatgpt: self.target.managed_chatgpt, env: self.env.clone(), mcp_servers: Vec::new(), ..Launch::default() };
        let probed = match scratch() {
            Ok(dir) => codex::probe_catalog(&command, &launch, &dir.path().to_string_lossy(), PROBE_LIMIT, self.target.catalog).await,
            Err(error) => Err(error),
        };
        let probe = match probed {
            Ok(probe) => probe,
            Err(error) => return self.step("Start", false, &error),
        };
        self.status.version = probe.version.clone();
        self.step("Version", true, if probe.version.is_empty() { "Codex named no version" } else { probe.version.as_str() });
        self.signed(Ok(codex_auth(&probe)), "");
        let models_failed = probe.failures.iter().find(|failure| failure.starts_with("model/list"));
        if self.target.catalog && self.target.provider.models == ModelSource::Codex {
            self.listed(models_failed.map_or_else(|| Ok(codex_models(&probe.models)), |failure| Err(failure.clone())));
        }
        self.status.limits = probe.limits.clone();
        for failure in probe.failures.iter().filter(|failure| !failure.starts_with("model/list")) {
            self.step("Codex", false, failure);
        }
    }

    /// Copilot's server, started without a session: its version, account, models and limits.
    async fn copilot(&mut self) {
        if !self.installed || self.target.disabled || !copilot::speaks(&self.target.command) {
            return;
        }
        let launch = Launch { env: self.env.clone(), ..Launch::default() };
        let probed = match scratch() {
            Ok(dir) => copilot::account::probe(&self.target.command, &launch, &dir.path().to_string_lossy(), PROBE_LIMIT, self.target.catalog).await,
            Err(error) => Err(error),
        };
        let probe = match probed {
            Ok(probe) => probe,
            Err(error) => return self.step("Start", false, &error),
        };
        self.step("Version", true, &probe.version);
        self.status.version = probe.version;
        let state = if probe.signed_in { AuthState::SignedIn } else { AuthState::SignedOut };
        self.signed(Ok(Auth { state, method: "GitHub".into(), email: probe.login, plan: probe.plan }), "");
        if !probe.refused.is_empty() {
            self.step("Access", false, &probe.refused);
        }
        if !probe.models.is_empty() {
            self.listed(Ok(listed_models(probe.models)));
        }
        self.status.limits = probe.limits;
        for failure in probe.failures {
            self.step("GitHub Copilot", false, &failure);
        }
    }

    /// The models of an ACP agent's session pickers: the agent starts once, in an empty directory, with its secrets.
    async fn session_models(&mut self) {
        let acp = catalog::run_path(&self.target.command) == RunPath::Acp;
        if !self.installed || self.foreign || self.target.provider.models != ModelSource::Session || !acp {
            return;
        }
        // The session's own variables: starting the agent reads their secret references, as a session does.
        let launch =
            Launch { negotiate_v2: self.target.provider.custom, env: self.target.env.clone(), antigravity_auth: self.target.antigravity_auth.clone(), mcp_servers: Vec::new(), ..Launch::default() };
        let late = format!("{} did not list its models within {} s.", self.target.provider.name, PROBE_LIMIT.as_secs());
        let listed = match scratch() {
            Ok(dir) => within(PROBE_LIMIT, late, agents::models(&self.target.command, &launch, &dir.path().to_string_lossy())).await,
            Err(error) => Err(error),
        };
        if self.target.provider.id == "pi" && !listed.as_ref().is_ok_and(|choices| !choices.is_empty()) {
            self.status.models = vec![Model { id: "default".into(), name: "Pi default".into(), ..Model::default() }];
            self.step("Models", false, "Pi did not list models. Using Pi default. Check login and /trust in Pi.");
            return;
        }
        self.listed(listed.map(listed_models));
    }

    /// The status with its health and the line the list shows.
    fn finish(mut self) -> ProviderStatus {
        // A session that answered is the check the account was waiting for.
        if self.unchecked && self.status.steps.iter().any(|step| step.name == "Models" && step.ok) {
            self.status.auth = Auth { state: AuthState::SignedIn, method: "Google account".into(), ..Auth::default() };
        }
        let failed = self.status.steps.iter().find(|step| !step.ok).map(|step| step.detail.clone());
        let broken = self.status.steps.iter().any(|step| !step.ok && matches!(step.name.as_str(), "Account" | "Version" | "Start"));
        let auth = &self.status.auth;
        (self.status.health, self.status.headline) = match (auth.state, failed) {
            _ if self.target.disabled => (Health::Disabled, "Turned off".to_string()),
            _ if !self.installed => (Health::Missing, "Not installed".to_string()),
            (_, Some(failed)) if self.foreign && matches!(self.target.provider.id.as_str(), "cursor" | "pi" | "fx") => (Health::Error, failed),
            _ if self.foreign => (Health::Error, "Another program named agent is on PATH".to_string()),
            (_, Some(failed)) if broken => (Health::Error, failed),
            (AuthState::SignedIn, failed) => (if failed.is_some() { Health::Warning } else { Health::Ready }, signed_in_as(auth)),
            (AuthState::SignedOut, _) => (Health::Warning, "Not signed in".to_string()),
            (AuthState::Unknown, Some(failed)) => (Health::Warning, failed),
            (AuthState::Unknown, None) if self.unchecked => (Health::Warning, "Antigravity is installed. Google account access is not checked yet.".to_string()),
            (AuthState::Unknown, None) if self.status.version.is_empty() => (Health::Ready, "Installed".to_string()),
            (AuthState::Unknown, None) => (Health::Ready, format!("Installed · {}", self.status.version)),
        };
        self.status
    }
}

fn listed_models(choices: Vec<Choice>) -> Vec<Model> {
    choices.into_iter().map(|choice| Model { id: choice.value, name: choice.name, description: choice.description, ..Model::default() }).collect()
}

/// An empty directory for an agent to start in, so it reads no repository's files.
pub(crate) fn credit_target(store: &Store, id: &str, account: &str) -> Result<(Vec<String>, Launch), String> {
    let source = target(store, id, account)?;
    if source.disabled {
        return Err("Provider is disabled.".into());
    }
    let command = if id == "codex" && !agents::speaks_codex(&source.command) {
        vec![catalog::locate("codex").ok_or("Codex is not installed.")?.to_string_lossy().into_owned(), "app-server".into()]
    } else {
        source.command
    };
    let env = source.env.into_iter().filter(|(_, value)| config::reference(value).is_none()).collect();
    Ok((command, Launch { env, ..Launch::default() }))
}

pub(crate) fn scratch() -> Result<tempfile::TempDir, String> {
    tempfile::Builder::new().prefix("ade-provider-probe-").tempdir().map_err(|error| format!("Cannot make a directory for the check: {error}"))
}

/// `work`'s result, or `late` once `limit` has passed. Late work is dropped, which closes its agent's input.
pub(crate) async fn within<T>(limit: Duration, late: String, work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    let (ring, rang) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(limit);
        let _ = ring.send_blocking(());
    });
    let mut work = pin!(work);
    let mut timer = pin!(rang.recv());
    std::future::poll_fn(move |context| match work.as_mut().poll(context) {
        Poll::Ready(done) => Poll::Ready(done),
        Poll::Pending => timer.as_mut().poll(context).map(|_| Err(late.clone())),
    })
    .await
}

/// What a command printed and how it exited.
#[derive(Debug, Default)]
pub(super) struct Ran {
    pub(super) code: Option<i32>,
    pub(super) stdout: String,
    pub(super) stderr: String,
}

impl Ran {
    pub(super) fn ok(&self) -> bool {
        self.code == Some(0)
    }

    fn exit(&self) -> String {
        self.code.map_or_else(|| "a signal".to_string(), |code| code.to_string())
    }

    /// Its first line of output, for a step: what it wrote to stderr, else to stdout.
    pub(super) fn said(&self) -> String {
        let text = if self.stderr.trim().is_empty() { &self.stdout } else { &self.stderr };
        let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("no output");
        line.chars().take(300).collect()
    }
}

/// Runs `program` with `args`, `env` over the app's variables, no terminal and no input, for at most `limit`.
pub(super) fn fx_output(program: &Path, args: &[&str], env: &[(String, String)]) -> Option<String> {
    let ran = run(program, args, env, Duration::from_secs(3)).ok()?;
    ran.ok().then_some(ran.stdout)
}

fn run(program: &Path, args: &[&str], env: &[(String, String)], limit: Duration) -> Result<Ran, String> {
    run_in(program, args, env, limit, None, None)
}

pub(super) fn profile_output(program: &Path, args: &[&str], home: &Path, limit: Duration) -> Result<String, String> {
    let ran = run_in(program, args, &[], limit, Some(home), None)?;
    if ran.ok() { Ok(ran.stdout) } else { Err("Unable to read Antigravity limits.".into()) }
}

/// Runs a program in `folder`, for the updates of agent CLIs.
pub(super) fn run_at(folder: &Path, program: &Path, args: &[&str], env: &[(String, String)], limit: Duration) -> Result<Ran, String> {
    run_in(program, args, env, limit, None, Some(folder))
}

fn run_in(program: &Path, args: &[&str], env: &[(String, String)], limit: Duration, profile_home: Option<&Path>, cwd: Option<&Path>) -> Result<Ran, String> {
    let name = program.file_name().unwrap_or(program.as_os_str()).to_string_lossy().into_owned();
    // The app's open files stay out of the agent's process.
    let mut command = attach::isolated(&program.to_string_lossy());
    command.args(args).envs(env.iter().map(|(key, value)| (key, value))).env("NO_COLOR", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    if let Some(home) = profile_home {
        for name in agents::ANTIGRAVITY_ENV {
            command.env_remove(name);
        }
        command
            .current_dir(home)
            .env("HOME", home)
            .env("USERPROFILE", home)
            .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1")
            .env("AGY_ACP_FORCE_FILE_STORAGE", "1")
            .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
            .env("SSH_CONNECTION", "127.0.0.1 0 127.0.0.1 0");
    }
    let mut child = command.spawn().map_err(|error| format!("Cannot start {name}: {error}"))?;
    let (stdout, stderr) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let started = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} {} did not answer within {} s.", args.join(" "), limit.as_secs_f64()));
            }
            Err(error) => return Err(format!("Cannot wait for {name}: {error}")),
        }
    };
    // A process the command left running may hold its output open: what came by then is enough.
    let read = |output: mpsc::Receiver<String>| output.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    Ok(Ran { code, stdout: read(stdout), stderr: read(stderr) })
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(OUTPUT_LIMIT).read_to_end(&mut bytes);
        }
        let _ = sender.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    receiver
}

/// The first version number in `text`: `0.179.0` of `codex-cli 0.179.0`, `2.1.353` of `2.1.353 (Claude Code)`.
pub(super) fn version_in(text: &str) -> String {
    let number = |word: &str| {
        let core = word.split(['-', '+']).next().unwrap_or_default();
        core.contains('.') && core.split('.').all(|part| !part.is_empty() && part.chars().all(|char| char.is_ascii_digit()))
    };
    let words = text.split(|char: char| char.is_whitespace() || matches!(char, '(' | ')' | ',' | ';' | '"' | '\''));
    words.map(|word| word.strip_prefix('v').unwrap_or(word)).find(|word| number(word)).unwrap_or_default().to_string()
}

/// `claude auth status --json`: `loggedIn`, and how, where Claude Code says.
fn claude_auth(ran: &Ran) -> Result<Auth, String> {
    let status: Value = serde_json::from_str(ran.stdout.trim()).map_err(|_| format!("claude auth status printed no status: {}", ran.said()))?;
    let Some(logged_in) = status["loggedIn"].as_bool() else { return Err(format!("claude auth status printed no loggedIn: {}", ran.said())) };
    if !logged_in {
        return Ok(Auth { state: AuthState::SignedOut, ..Auth::default() });
    }
    let method = match (status["authMethod"].as_str().unwrap_or_default(), status["apiProvider"].as_str().unwrap_or_default()) {
        (_, "bedrock") => "Amazon Bedrock",
        (_, "vertex") => "Google Vertex AI",
        (_, "foundry") => "Microsoft Foundry",
        ("claude.ai" | "claudeai" | "oauth" | "oauth_token", _) => "Claude account",
        ("api_key" | "apiKey" | "console", _) => "API key",
        ("none", _) => "",
        (other, _) => other,
    };
    let email = first_text(&status, &["/email", "/emailAddress", "/account/email", "/account/emailAddress", "/oauthAccount/emailAddress"]);
    let plan = first_text(&status, &["/subscriptionType", "/plan", "/account/subscriptionType", "/organization/plan"]);
    Ok(Auth { state: AuthState::SignedIn, method: method.to_string(), email, plan })
}

/// `kiro-cli whoami --format json`: `{"account":null}` with a failed exit is signed out. Only the first line is read,
/// since an Identity Center login follows it with a `Profile:` block in plain text.
fn kiro_auth(ran: &Ran, api_key: bool) -> Result<Auth, String> {
    if !ran.ok() {
        if ran.stdout.contains("\"account\":null") {
            return Ok(Auth { state: AuthState::SignedOut, ..Auth::default() });
        }
        return Err(format!("kiro-cli whoami exited with {}: {}", ran.exit(), ran.said()));
    }
    let first = ran.stdout.trim_start().lines().next().unwrap_or_default();
    let account: Value = serde_json::from_str(first.trim()).unwrap_or_default();
    if account["accountType"] == "ApiKey" || api_key {
        return Ok(Auth { state: AuthState::SignedIn, method: "Kiro API key".into(), ..Auth::default() });
    }
    Ok(Auth { state: AuthState::SignedIn, method: "Kiro account".into(), email: text(&account["email"]), plan: String::new() })
}

/// What `fx status --json` says: `auth` names the login method, `missing` when signed out, with `auth_help` saying how
/// to sign in; `model` is fx's default model.
struct FxStatus {
    auth: Auth,
    help: String,
    model: String,
}

fn fx_status(ran: &Ran) -> Result<FxStatus, String> {
    if !ran.ok() {
        return Err(format!("fx status exited with {}: {}", ran.exit(), ran.said()));
    }
    let status: Value = serde_json::from_str(ran.stdout.trim()).map_err(|_| format!("fx status printed no status: {}", ran.said()))?;
    let auth = match status["auth"].as_str().map(str::trim).unwrap_or_default() {
        "" => Auth::default(),
        "missing" => Auth { state: AuthState::SignedOut, ..Auth::default() },
        method => Auth { state: AuthState::SignedIn, method: method.to_string(), ..Auth::default() },
    };
    Ok(FxStatus { auth, help: text(&status["auth_help"]), model: text(&status["model"]) })
}

/// `fx models --json`: `ids`, with each model's name and reasoning efforts in `models` from fx 0.0.14.
pub(super) fn fx_models(stdout: &str, default: &str) -> Option<Vec<Model>> {
    let listed: Value = serde_json::from_str(stdout.trim()).ok()?;
    let about: &[Value] = listed["models"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut models: Vec<Model> = Vec::new();
    for id in listed["ids"].as_array()?.iter().filter_map(some_text) {
        if models.iter().any(|model| model.id == id) {
            continue;
        }
        let model = about.iter().find(|model| model["id"] == id);
        let name = model.and_then(|model| some_text(&model["name"])).unwrap_or(id).to_string();
        let efforts = model.map(|model| strings(&model["efforts"])).unwrap_or_default();
        models.push(Model { id: id.to_string(), name, default: id == default, efforts, ..Model::default() });
    }
    Some(models)
}

/// `kiro-cli chat --list-models --format json`: `models` with `model_id` and `model_name`, and `default_model`.
fn kiro_models(stdout: &str) -> Option<Vec<Model>> {
    let listed: Value = serde_json::from_str(stdout.trim()).ok()?;
    let default = listed["default_model"].as_str().unwrap_or_default();
    let models = listed["models"].as_array()?.iter().filter_map(|model| {
        let id = some_text(&model["model_id"])?;
        let name = some_text(&model["model_name"]).unwrap_or(id).to_string();
        Some(Model { id: id.to_string(), name, description: text(&model["description"]), default: id == default, ..Model::default() })
    });
    Some(models.collect())
}

/// `account/read`'s account as the page shows it.
fn codex_auth(probe: &codex::Probe) -> Auth {
    let state = match (probe.account.is_empty(), probe.needs_login) {
        (false, _) => AuthState::SignedIn,
        (true, true) => AuthState::SignedOut,
        (true, false) => AuthState::Unknown,
    };
    let method = match probe.account.as_str() {
        "chatgpt" => "ChatGPT",
        "apiKey" => "API key",
        other => other,
    };
    let workspace = if probe.workspace.is_empty() { String::new() } else { format!(" · {}", probe.workspace) };
    Auth { state, method: method.to_string(), email: probe.email.clone(), plan: format!("{}{workspace}", probe.plan).trim_start_matches(" · ").to_string() }
}

/// `model/list`'s models as the composer lists them: a hidden one only when it is the default.
fn codex_models(models: &[Value]) -> Vec<Model> {
    let shown = models.iter().filter(|model| model["hidden"] != true || model["isDefault"] == true);
    shown
        .filter_map(|model| {
            let id = some_text(&model["model"]).or_else(|| some_text(&model["id"]))?;
            Some(Model {
                id: id.to_string(),
                name: some_text(&model["displayName"]).unwrap_or(id).to_string(),
                description: text(&model["description"]),
                default: model["isDefault"] == true,
                efforts: model["supportedReasoningEfforts"].as_array().into_iter().flatten().filter_map(|effort| some_text(&effort["reasoningEffort"])).map(str::to_string).collect(),
                default_effort: text(&model["defaultReasoningEffort"]),
            })
        })
        .collect()
}

/// "Signed in as dev@example.com · Plus", or how when there is no email.
fn signed_in_as(auth: &Auth) -> String {
    let plan = if auth.plan.is_empty() { String::new() } else { format!(" · {}", capitalized(&auth.plan)) };
    match (auth.email.is_empty(), auth.method.is_empty()) {
        (false, _) => format!("Signed in as {}{plan}", auth.email),
        (true, false) => format!("Signed in with {}{plan}", auth.method),
        (true, true) => format!("Signed in{plan}"),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

fn first_text(value: &Value, pointers: &[&str]) -> String {
    pointers.iter().find_map(|pointer| value.pointer(pointer).and_then(some_text)).unwrap_or_default().to_string()
}

fn text(value: &Value) -> String {
    some_text(value).unwrap_or_default().to_string()
}

fn some_text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|text| !text.is_empty())
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(some_text).map(str::to_string).collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn terminal_target(id: &str, program: &Path, env: Vec<(String, String)>) -> Target {
        let provider = catalog::all(&[]).into_iter().find(|provider| provider.id == id).unwrap();
        Target {
            provider,
            command: vec!["terminal".into(), program.to_string_lossy().into_owned()],
            env,
            account: String::new(),
            home: None,
            antigravity_auth: None,
            disabled: false,
            catalog: true,
            managed_chatgpt: false,
        }
    }

    #[test]
    fn a_secret_reference_is_never_read_for_a_status_and_leaves_a_sign_out_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let seen = dir.path().join("seen");
        let claude = script(
            dir.path(),
            "claude",
            &format!(
                r#"echo "${{ADE_PROBE_TEST_TOKEN-unset}} ${{ADE_PROBE_TEST_PROXY-unset}}" >> '{}'
case "$1" in
  --version) echo "2.1.353 (Claude Code)";;
  auth) echo '{{"loggedIn":false,"authMethod":"none"}}'; exit 1;;
esac
"#,
                seen.display()
            ),
        );
        let env = vec![("ADE_PROBE_TEST_TOKEN".to_string(), "keychain:ade-probe-test".to_string()), ("ADE_PROBE_TEST_PROXY".to_string(), "http://proxy:3128".to_string())];
        let mut probe = Probe::new(terminal_target("claude-terminal", &claude, env));
        probe.check();
        let status = probe.finish();
        assert_eq!(std::fs::read_to_string(&seen).unwrap(), "unset http://proxy:3128\nunset http://proxy:3128\n");
        assert_eq!(status.auth.state, AuthState::Unknown);
        assert!(status.steps.last().unwrap().detail.contains("1 secret references"), "{:?}", status.steps);
        assert_eq!(status.health, Health::Ready);
    }

    #[test]
    fn a_command_past_its_limit_is_stopped_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let slow = script(dir.path(), "slow", "exec sleep 30\n");
        let started = Instant::now();
        let error = run(&slow, &["--version"], &[], Duration::from_millis(200)).unwrap_err();
        assert_eq!(error, "slow --version did not answer within 0.2 s.");
        assert!(started.elapsed() < Duration::from_secs(5));
        let fails = script(dir.path(), "fails", "echo 'token sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789' >&2; exit 3\n");
        let ran = run(&fails, &[], &[], COMMAND_LIMIT).unwrap();
        assert_eq!((ran.ok(), ran.exit()), (false, "3".to_string()));
        let mut probe = Probe::new(terminal_target("claude-terminal", &fails, Vec::new()));
        probe.step("Version", false, &ran.said());
        assert!(!probe.status.steps[0].detail.contains("abcdefghijklmnopqrstuvwxyz"), "{:?}", probe.status.steps);
    }
}
