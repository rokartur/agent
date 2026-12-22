//! The providers the page lists: T3's first, then the rest of ADE's known agents, then the local ACP commands of
//! `providers.custom`. A known agent's command line, install line and login come from `agents::KNOWN`; this adds the
//! id T3 gives it, how it signs out and tells its sign-in, and where its models come from.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use ade_core::agents::{self, KNOWN, Known};
use ade_core::store::{Settings, Store};

use super::config::{self, Config, Custom};
use super::{ModelSource, ProviderEntry, ProvidersView, RunPath};

/// How a provider tells whether it is signed in, without printing a secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SignIn {
    /// `account/read` of `codex app-server`.
    Codex,
    /// `claude auth status --json`.
    Claude,
    /// `kiro-cli whoami --format json`.
    Kiro,
    /// `fx status --json`.
    Fx,
    /// The accounts saved in `~/.agents`, which Agent CLI keeps itself.
    Saved,
    /// Nothing tells without a session.
    Unknown,
}

/// One provider as the page knows it, with `agents::KNOWN`'s parts filled in. `Known` has no `Debug` or `PartialEq`,
/// so neither has this.
#[derive(Clone)]
pub(super) struct Provider {
    pub id: String,
    pub name: String,
    pub t3: Option<&'static str>,
    /// The known agent whose settings, `agents.<name>`, and accounts apply.
    pub known: Option<&'static Known>,
    pub custom: bool,
    pub command: Vec<String>,
    pub install: String,
    pub login: Vec<String>,
    pub logout: Vec<String>,
    /// Other ways to sign in, each with the arguments it adds to `login`.
    pub methods: &'static [(&'static str, &'static [&'static str])],
    pub hint: &'static str,
    pub sign_in: SignIn,
    pub models: ModelSource,
    pub note: &'static str,
}

impl Provider {
    /// The variable that points the agent at an account's config directory; empty when it keeps one login.
    pub fn home(&self) -> &'static str {
        self.known.map_or("", |known| known.home)
    }
}

/// A row of the catalog. For a known agent, `name`, `command` and `install` are `agents::KNOWN`'s and an empty
/// `login` is too.
struct Entry {
    known: Option<&'static str>,
    id: &'static str,
    name: &'static str,
    t3: Option<&'static str>,
    command: &'static [&'static str],
    install: &'static str,
    login: &'static [&'static str],
    logout: &'static [&'static str],
    methods: &'static [(&'static str, &'static [&'static str])],
    hint: &'static str,
    sign_in: SignIn,
    models: ModelSource,
    note: &'static str,
}

const FINISH: &str = "Finish the sign-in in the terminal or the browser it opens, then close the terminal.";
const SLASH_LOGIN: &str = "Type /login in the agent, finish the sign-in, then close the terminal.";
const LOGIN_PANEL: &str = "Pick a provider on the /login panel, finish its sign-in, then close the terminal.";
const AGENT_CLI: &str =
    "Agent CLI keeps its own providers, accounts and limits: /login, /account and /usage in an Agent CLI session. It moves to another account at a limit by itself, as its accounts settings say.";

const BASE: Entry =
    Entry { known: None, id: "", name: "", t3: None, command: &[], install: "", login: &[], logout: &[], methods: &[], hint: FINISH, sign_in: SignIn::Unknown, models: ModelSource::Session, note: "" };

/// The catalog in the page's order: T3's providers, Agent CLI, the other agents ADE knows, the terminal ones.
const ENTRIES: [Entry; 21] = [
    Entry {
        known: Some("Codex"),
        id: "codex",
        t3: Some("codex"),
        logout: &["codex", "logout"],
        methods: &[("device", &["--device-auth"])],
        sign_in: SignIn::Codex,
        models: ModelSource::Codex,
        ..BASE
    },
    // `claude auth login` signs in directly; KNOWN's `claude` would open the TUI first.
    Entry {
        known: Some("Claude Code"),
        id: "claudeAgent",
        t3: Some("claudeAgent"),
        login: &["claude", "auth", "login"],
        logout: &["claude", "auth", "logout"],
        methods: &[("claudeai", &["--claudeai"]), ("console", &["--console"]), ("sso", &["--sso"])],
        sign_in: SignIn::Claude,
        note: "Runs through the Claude Agent ACP bridge, claude-agent-acp, on Claude Code's own login.",
        ..BASE
    },
    Entry {
        known: Some("Grok Build"),
        id: "cursor",
        t3: Some("cursor"),
        logout: &["node", "logout"],
        note: "Local Cursor SDK. Node.js 22.13 or later and a Grok Build subscription are required. Changing the sign-in stops this account's running threads and keeps their history.",
        ..BASE
    },
    Entry { known: Some("Cursor"), id: "cursor-acp", logout: &["cursor-agent", "logout"], note: "The standalone Cursor Agent CLI over ACP uses its own login.", ..BASE },
    Entry {
        known: Some("OpenCode"),
        id: "opencode",
        t3: Some("opencode"),
        logout: &["opencode", "auth", "logout"],
        note: "Use the CLI over ACP, start a managed server or connect to a configured OpenCode service.",
        ..BASE
    },
    Entry {
        id: "antigravity",
        known: Some("Antigravity"),
        name: "Antigravity",
        t3: Some("antigravity"),
        command: &["agy", "acp"],
        login: &["agy", "acp", "--login"],
        logout: &["agy", "logout"],
        note: "Agent uses agy on PATH first, then the managed Antigravity runtime.",
        ..BASE
    },
    Entry {
        id: "kiro",
        known: Some("Kiro"),
        t3: Some("kiro"),
        note: "Sign in with kiro-cli login or add a KIRO_API_KEY reference in Environment. Choose your agent in the composer. Supervised reviews file changes at the end of the turn.",
        logout: &["kiro-cli", "logout"],
        sign_in: SignIn::Kiro,
        models: ModelSource::Kiro,
        ..BASE
    },
    Entry {
        id: "fx",
        known: Some("fx"),
        t3: Some("fx"),
        sign_in: SignIn::Fx,
        models: ModelSource::Fx,
        note: "Every fx session on this computer shares fx's login; `fx login <backend>` signs in to one backend.",
        ..BASE
    },
    Entry {
        id: "muse",
        known: Some("Muse Code"),
        t3: Some("muse"),
        models: ModelSource::Session,
        note: "Run muse login or add a META_API_KEY reference in this provider’s Environment. System keys are ignored. Refresh lists models without checking login. Auto uses the Muse reviewer. Auto-accept edits and rewind are unavailable.",
        ..BASE
    },
    Entry {
        id: "pi",
        known: Some("Pi"),
        t3: Some("pi"),
        hint: SLASH_LOGIN,
        models: ModelSource::Session,
        note: "Pi 0.84.3+ requires Node.js 22.19+. Sign in with /login in Pi. Use /trust in Pi for project extensions, or add --no-approve to keep them disabled.",
        ..BASE
    },
    // `agent acp --login` opens the TUI on its /login panel, as an editor's terminal login does.
    Entry { known: Some("agent"), id: "agent", login: &["agent", "acp", "--login"], hint: LOGIN_PANEL, models: ModelSource::AgentCli, note: AGENT_CLI, ..BASE },
    Entry { known: Some("agent serve"), id: "agent-serve", login: &["agent", "acp", "--login"], hint: LOGIN_PANEL, sign_in: SignIn::Saved, models: ModelSource::AgentCli, note: AGENT_CLI, ..BASE },
    Entry { known: Some("Gemini CLI"), id: "gemini", ..BASE },
    Entry { known: Some("GitHub Copilot"), id: "copilot", hint: SLASH_LOGIN, ..BASE },
    Entry { known: Some("Qwen Code"), id: "qwen", ..BASE },
    Entry { known: Some("Auggie CLI"), id: "auggie", ..BASE },
    Entry { known: Some("Cline"), id: "cline", ..BASE },
    Entry { known: Some("goose"), id: "goose", ..BASE },
    Entry { known: Some("Mistral Vibe"), id: "vibe", ..BASE },
    Entry {
        known: Some("Claude Code in a terminal"),
        id: "claude-terminal",
        login: &["claude", "auth", "login"],
        logout: &["claude", "auth", "logout"],
        methods: &[("claudeai", &["--claudeai"]), ("console", &["--console"]), ("sso", &["--sso"])],
        sign_in: SignIn::Claude,
        models: ModelSource::None,
        ..BASE
    },
    Entry {
        known: Some("Codex in a terminal"),
        id: "codex-terminal",
        logout: &["codex", "logout"],
        methods: &[("device", &["--device-auth"])],
        sign_in: SignIn::Codex,
        models: ModelSource::None,
        ..BASE
    },
];

/// Every provider: the catalog, then `custom`, each a local ACP command of T3's `acpRegistry` driver.
pub(super) fn all(custom: &[Custom]) -> Vec<Provider> {
    let mut providers: Vec<Provider> = ENTRIES.iter().map(resolve).collect();
    providers.extend(custom.iter().map(|custom| Provider {
        id: custom_id(&custom.name),
        name: if custom.instance.label.is_empty() { custom.name.clone() } else { custom.instance.label.clone() },
        t3: Some("acpRegistry"),
        known: None,
        custom: true,
        command: custom.command.clone(),
        install: String::new(),
        login: Vec::new(),
        logout: Vec::new(),
        methods: &[],
        hint: FINISH,
        sign_in: SignIn::Unknown,
        models: ModelSource::Session,
        note: "",
    }));
    providers
}

pub(super) fn custom_id(name: &str) -> String {
    format!("custom:{name}")
}

/// Provider `id` of the catalog or of `providers.custom`.
pub(super) fn find(store: &Store, id: &str) -> Result<Provider, String> {
    let provider = all(&config::read(store).custom).into_iter().find(|provider| provider.id == id).ok_or_else(|| format!("There is no provider {id}. Reopen the providers page."))?;
    if !permitted(store, &provider) {
        return Err(format!("{} restricts access to this provider.", store.policy.owner()));
    }
    Ok(provider)
}

pub(super) fn permitted(store: &Store, provider: &Provider) -> bool {
    store.policy.allows_driver(provider.t3.unwrap_or(provider.id.as_str()))
}

/// The known agent's name, which keys its accounts' limits, of the catalog's provider `id`.
pub(super) fn agent_name(id: &str) -> Option<&'static str> {
    ENTRIES.iter().find(|entry| entry.id == id).and_then(|entry| entry.known)
}

fn resolve(entry: &Entry) -> Provider {
    let known = entry.known.map(|name| KNOWN.iter().find(|known| known.name == name).expect("the catalog names agents of KNOWN"));
    let strings = |args: &[&str]| args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
    let login = if entry.login.is_empty() { known.map(|known| strings(known.login)).unwrap_or_default() } else { strings(entry.login) };
    Provider {
        id: entry.id.to_string(),
        name: known.map_or(entry.name, |known| known.name).to_string(),
        t3: entry.t3,
        known,
        custom: false,
        command: known.map_or_else(|| strings(entry.command), Known::command_line),
        install: known.map_or(entry.install, |known| known.install).to_string(),
        login,
        logout: strings(entry.logout),
        methods: entry.methods,
        hint: entry.hint,
        sign_in: entry.sign_in,
        models: entry.models,
        note: entry.note,
    }
}

/// The providers the window offers. Every thread runs on Agent; Antigravity's models run on Google's own CLI, whose
/// accounts are its own.
const OFFERED: [&str; 2] = ["agent-serve", "antigravity"];

/// The page: each provider with what the device's settings and `PATH` say of it.
pub(super) fn view(store: &Store) -> ProvidersView {
    let settings = store.settings(None);
    let config = config::read(store);
    let providers = all(&config.custom).into_iter().filter(|provider| permitted(store, provider)).map(|provider| entry(store, &settings, &config, provider)).collect();
    ProvidersView { providers, failover: config.failover.clone(), providers_locked: store.locked(&["providers"]), agents_locked: store.locked(&["agents"]), max_mode: store.policy.max_mode.clone() }
}

fn entry(store: &Store, settings: &Settings, config: &Config, provider: Provider) -> ProviderEntry {
    let runs = command_of(store, settings, &provider);
    let program = if provider.id == "opencode" && super::opencode::external(store) { "node" } else { program_of(&runs) }.to_string();
    let own = provider.known.and_then(|known| settings.agents.get(known.name));
    let mut project_enabled = Default::default();
    let mut accent = own.map(|a| a.accent.as_str()).unwrap_or_default();
    let vars = own.map(|own| &own.env);
    let mut env: Vec<_> = vars.into_iter().flatten().map(|(name, value)| config::listed(name, value)).collect();
    if let Some(item) = config.custom.iter().find(|c| custom_id(&c.name) == provider.id) {
        if item.registry.is_none() && !store.locked(&["providers"]) {
            project_enabled = item.instance.projects.clone();
        }
        accent = &item.instance.accent;
        env.extend(item.instance.env.iter().map(|(name, value)| config::listed(name, value)));
    }
    ProviderEntry {
        project_enabled,
        accent: if super::defaults::valid_accent(accent) { accent.into() } else { String::new() },
        id: provider.id.clone(),
        name: if provider.id == "agent-serve" && !config.all { "Agent".into() } else { provider.name.clone() },
        offered: config.all || OFFERED.contains(&provider.id.as_str()),
        t3: provider.t3.map(str::to_string),
        custom: provider.custom,
        run: run_path(&runs),
        path: if provider.id == "cursor" && !super::grok::installed(store) { None } else { locate(&program).map(|path| config::tilde(&path.to_string_lossy())) },
        command: provider.command.clone(),
        runs,
        program,
        install: provider.install.clone(),
        enabled: !config.disabled.contains(&provider.id),
        accounts_supported: !provider.home().is_empty(),
        accounts: own.map(|own| own.accounts.clone()).unwrap_or_default(),
        default_account: own.map(|own| own.account.clone()).unwrap_or_default(),
        can_login: !provider.login.is_empty(),
        can_logout: !provider.logout.is_empty(),
        login_methods: provider.methods.iter().map(|(method, _)| method.to_string()).collect(),
        models: provider.models,
        env,
        note: provider.note.to_string(),
    }
}

/// The command line a new session of `provider` starts: a known agent's carries its settings' command and arguments.
pub(super) fn command_of(store: &Store, settings: &Settings, provider: &Provider) -> Vec<String> {
    match provider.known {
        Some(known) => {
            let (mut command, mut launch) = agents::launch(settings, &provider.command, None, &store.accounts());
            let account = settings.agents.get(known.name).map_or("", |own| own.account.as_str());
            super::profile::apply(store, known.name, account, &mut command, &mut launch.env);
            if provider.id == "cursor" {
                return vec!["node".into(), "@cursor/sdk".into()];
            }
            if provider.id == "antigravity" {
                super::antigravity::resolve(store, &mut command);
            }
            command
        }
        None => super::registry::resolve(store, &provider.command).unwrap_or_default(),
    }
}

/// The program of `command`, after `terminal` for a terminal agent.
pub(super) fn program_of(command: &[String]) -> &str {
    command.iter().find(|arg| *arg != "terminal").map_or("", String::as_str)
}

pub(super) fn run_path(command: &[String]) -> RunPath {
    if command.first().is_some_and(|first| first == "terminal") {
        RunPath::Terminal
    } else if agents::attaches(command) {
        RunPath::AgentServe
    } else if agents::speaks_codex(command) {
        RunPath::Codex
    } else {
        RunPath::Acp
    }
}

/// Where `program` is: itself when it is a path, else the first directory of the app's `PATH` that has it.
pub(super) fn locate(program: &str) -> Option<PathBuf> {
    locate_in(program, &agents::path())
}

fn locate_in(program: &str, path: &OsStr) -> Option<PathBuf> {
    if program.is_empty() {
        return None;
    }
    let given = Path::new(program);
    if given.components().count() > 1 {
        return if runnable(given) { Some(given.to_path_buf()) } else { None };
    }
    // Windows runs `codex.cmd` for `codex`, as npm installs it.
    let names: Vec<String> =
        if cfg!(windows) && given.extension().is_none() { ["", ".exe", ".cmd", ".bat"].iter().map(|extension| format!("{program}{extension}")).collect() } else { vec![program.to_string()] };
    std::env::split_paths(path).flat_map(|dir| names.iter().map(move |name| dir.join(name))).find(|candidate| runnable(candidate))
}

fn runnable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata().is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_catalog_has_every_known_agent_once_and_every_provider_of_t3() {
        for known in &KNOWN {
            assert_eq!(ENTRIES.iter().filter(|entry| entry.known == Some(known.name)).count(), 1, "{}", known.name);
        }
        let ids: HashSet<&str> = ENTRIES.iter().map(|entry| entry.id).collect();
        assert_eq!(ids.len(), ENTRIES.len(), "ids are unique");
        let t3: HashSet<&str> = all(&[Custom { instance: Default::default(), credentials: Default::default(), registry: None, name: "Devin".into(), command: vec!["dsh".into(), "acp".into()] }])
            .iter()
            .filter_map(|provider| provider.t3)
            .collect();
        for driver in ["codex", "claudeAgent", "cursor", "opencode", "antigravity", "kiro", "fx", "muse", "pi", "acpRegistry"] {
            assert!(t3.contains(driver), "T3's {driver} has no provider");
        }
    }

    #[test]
    fn each_provider_runs_the_way_the_window_can_run_it() {
        let providers = all(&[]);
        let run = |id: &str| run_path(&providers.iter().find(|provider| provider.id == id).unwrap().command);
        assert_eq!(run("codex"), RunPath::Codex);
        assert_eq!(run("claudeAgent"), RunPath::Acp);
        assert_eq!(run("kiro"), RunPath::Acp);
        assert_eq!(run("agent-serve"), RunPath::AgentServe);
        assert_eq!(run("muse"), RunPath::Acp);
        assert_eq!(run("pi"), RunPath::Acp);
        let codex = providers.iter().find(|provider| provider.id == "codex").unwrap();
        assert_eq!((codex.home(), codex.login.as_slice(), codex.install.as_str()), ("CODEX_HOME", ["codex".to_string(), "login".to_string()].as_slice(), "npm install -g @openai/codex"));
        let claude = providers.iter().find(|provider| provider.id == "claudeAgent").unwrap();
        assert_eq!((claude.home(), claude.login.join(" ")), ("CLAUDE_CONFIG_DIR", "claude auth login".to_string()));
        assert_eq!(agent_name("codex"), Some("Codex"));
        assert_eq!(agent_name("kiro"), Some("Kiro"));
    }

    #[test]
    fn the_window_offers_agent_and_antigravity_unless_the_settings_ask_for_all() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let offered = |store: &Store| view(store).providers.into_iter().filter(|entry| entry.offered).map(|entry| entry.name).collect::<Vec<_>>();
        let mut names = offered(&store);
        names.sort();
        assert_eq!(names, ["Agent", "Antigravity"]);
        // A Codex thread from before still finds its agent.
        assert!(view(&store).providers.iter().any(|entry| entry.id == "codex" && !entry.offered));
        store.set_key(None, &["providers", "showAll"], Some(serde_json::json!(true))).unwrap();
        assert_eq!(offered(&store).len(), ENTRIES.len());
    }

    #[test]
    fn a_program_is_found_on_path_only_when_it_runs() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("fake-codex");
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        let plain = dir.path().join("notes");
        std::fs::write(&plain, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(locate_in("notes", dir.path().as_os_str()), None, "a file that does not run is not a program");
        }
        let path = std::env::join_paths([Path::new("/no/such/dir"), dir.path()]).unwrap();
        assert_eq!(locate_in("fake-codex", &path), Some(program.clone()));
        assert_eq!(locate_in(&program.to_string_lossy(), OsStr::new("")), Some(program.clone()));
        assert_eq!(locate_in("missing", &path), None);
        assert_eq!(locate_in("", &path), None);
        assert_eq!(program_of(&["terminal".into(), "pi".into()]), "pi");
    }
}
