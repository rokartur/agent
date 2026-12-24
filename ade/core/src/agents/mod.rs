//! `enum Agent` and its functions; each adapter turns its process's output into `Event`s.

pub mod acp;
pub mod attach;
pub mod codex;
pub mod mcp;
pub mod onepassword;
pub mod rpc;
pub mod terminal;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::task::Poll;

use serde_json::{Value, json};

use crate::event::{Choice, ConfigOption, Event, Tokens};
use crate::store::Settings;
use crate::workspace::pull_request;

/// An agent ADE knows by name: the command line that starts it, the command that installs it, the one that signs in
/// in a terminal (empty when it has none), and the variable that points it at an account's config directory (empty
/// when it takes none).
pub struct Known {
    pub name: &'static str,
    pub command: &'static [&'static str],
    pub install: &'static str,
    pub login: &'static [&'static str],
    pub home: &'static str,
}

/// The README's install line for this system. cmd runs it on Windows, so it starts PowerShell itself.
const INSTALL_AGENT: &str =
    if cfg!(windows) { "powershell -NoProfile -ExecutionPolicy Bypass -Command \"irm https://agent.rokartur.com/install.ps1 | iex\"" } else { "curl -fsSL https://agent.rokartur.com/install.sh | sh" };

/// ACP agents, Codex, and agent CLIs that run in their own TUI through the `terminal` adapter. The ACP Registry's
/// agents (cdn.agentclientprotocol.com, read 2026-12-11) that install a program on `PATH` are listed too.
pub const KIRO: [&str; 4] = ["kiro-cli", "acp", "--agent-engine=v3", "--auth-method=cli"];
pub const KNOWN: [Known; 21] = [
    Known { name: "agent", command: &["agent", "acp"], install: INSTALL_AGENT, login: &["agent"], home: "" },
    Known { name: "agent serve", command: &["agent", "serve"], install: INSTALL_AGENT, login: &["agent"], home: "" },
    Known { name: "Codex", command: &["codex", "app-server"], install: "npm install -g @openai/codex", login: &["codex", "login"], home: "CODEX_HOME" },
    Known { name: "Gemini CLI", command: &["gemini", "--experimental-acp"], install: "npm install -g @google/gemini-cli", login: &["gemini"], home: "" },
    Known { name: "OpenCode", command: &["opencode", "acp"], install: "npm install -g opencode-ai", login: &["opencode", "auth", "login"], home: "" },
    Known {
        name: "Claude Code",
        command: &["claude-agent-acp"],
        install: "npm install -g @agentclientprotocol/claude-agent-acp @anthropic-ai/claude-code",
        login: &["claude"],
        home: "CLAUDE_CONFIG_DIR",
    },
    Known { name: "Claude Code in a terminal", command: &["terminal", "claude"], install: "npm install -g @anthropic-ai/claude-code", login: &["claude"], home: "CLAUDE_CONFIG_DIR" },
    Known { name: "Codex in a terminal", command: &["terminal", "codex"], install: "npm install -g @openai/codex", login: &["codex", "login"], home: "CODEX_HOME" },
    Known { name: "GitHub Copilot", command: &["copilot", "--acp"], install: "npm install -g @github/copilot", login: &["copilot"], home: "" },
    Known { name: "Qwen Code", command: &["qwen", "--acp"], install: "npm install -g @qwen-code/qwen-code", login: &["qwen"], home: "" },
    Known { name: "Auggie CLI", command: &["auggie", "--acp"], install: "npm install -g @augmentcode/auggie", login: &["auggie", "login"], home: "" },
    Known { name: "Cline", command: &["cline", "--acp"], install: "npm install -g cline", login: &["cline"], home: "" },
    Known { name: "goose", command: &["goose", "acp"], install: "brew install block-goose-cli", login: &["goose", "configure"], home: "" },
    Known { name: "Muse Code", command: &["muse", "msp"], install: "https://dev.meta.ai/docs/muse-code", login: &["muse", "login"], home: "" },
    Known { name: "fx", command: &["fx", "acp"], install: "https://fx.sh", login: &["fx", "login"], home: "" },
    Known { name: "Kiro", command: &KIRO, install: "https://kiro.dev/docs/cli/", login: &["kiro-cli", "login"], home: "" },
    Known { name: "Pi", command: &["pi", "--mode", "rpc"], install: "npm install -g --ignore-scripts @earendil-works/pi-coding-agent", login: &["pi"], home: "PI_CODING_AGENT_DIR" },
    Known { name: "Grok Build", command: &["ade-grok", "acp"], install: "@cursor/sdk 1.5.5 · Node.js 22.13 or later", login: &["node", "login"], home: "ADE_GROK_HOME" },
    Known { name: "Cursor", command: &["cursor-agent", "acp"], install: "curl https://cursor.com/install -fsS | bash", login: &["cursor-agent", "login"], home: "" },
    Known { name: "Mistral Vibe", command: &["vibe-acp"], install: "uv tool install mistral-vibe", login: &["vibe"], home: "" },
    Known { name: "Antigravity", command: &["agy", "acp"], install: "Install the managed runtime in Settings → Providers → Antigravity.", login: &["agy", "acp", "--login"], home: "GEMINI_HOME" },
];

impl Known {
    /// The program the agent runs, after `terminal` for a TUI agent.
    pub fn program(&self) -> &'static str {
        self.command.iter().find(|program| **program != "terminal").expect("a program")
    }

    pub fn command_line(&self) -> Vec<String> {
        self.command.iter().map(|arg| arg.to_string()).collect()
    }
}

/// The known agent `command` starts, by its command line as `KNOWN` lists it.
pub fn known(command: &[String]) -> Option<&'static Known> {
    KNOWN.iter().find(|known| known.command.iter().eq(command.iter()))
}

/// Every known agent and whether its program is in a directory of `path`.
pub fn detect(path: &OsStr) -> Vec<(&'static Known, bool)> {
    KNOWN.iter().map(|known| (known, find_program(known.program(), path).is_some())).collect()
}

/// What a start needs beside the agent's command line: its environment and the MCP servers every session gets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launch {
    pub env: Vec<(String, String)>,
    /// User settings. Resolve references only when preparing the ACP request, never during discovery.
    pub mcp_templates: Vec<Value>,
    /// Per-session name rules for providers that can disable individual skills.
    pub disabled_skills: Vec<String>,
    /// Server names to disable in the native agent configuration for this session.
    pub disabled_agent_mcp: Vec<String>,
    /// Explicitly shared public OAuth client registrations for native adapters.
    pub public_mcp_clients: Vec<Value>,
    /// Stdio launchers for explicitly shared signed-in MCP servers (Codex session overrides).
    pub codex_mcp_gateways: Vec<Value>,
    /// Runtime objects, passed as-is. Device credentials and paths must never be interpolated.
    pub mcp_servers: Vec<Value>,
    pub codex_visual: Option<codex::visual::Policy>,
    /// Negotiated only for a local interactive Claude ACP session.
    pub prompt_suggestions: bool,
    /// Only Claude ACP understands the per-session idle cache setting.
    pub claude_idle_compaction: Option<bool>,
    /// Allow the Claude runtime to prepare a summary in the background.
    pub claude_precompute: bool,
    /// A separate ChatGPT connection has no speed tiers or in-app limits.
    pub codex_chatgpt: bool,
    /// Only device settings may opt into Claude's browser integration.
    pub claude_chrome: Option<bool>,
    /// Only device-configured local ACP agents opt in to preview negotiation.
    pub negotiate_v2: bool,
    pub adapter_error: Option<String>,
    pub antigravity_auth: Option<Result<String, String>>,
    pub detect_claude_chrome: bool,
    /// Preserve the provider identity even when a profile replaces its executable.
    pub own_github_login: bool,
    pub fx: Option<FxSession>,
    pub kiro: bool,
    pub gemini: bool,
    /// It may start in a pull request's worktree: a switch keeps the request's own settings out, or the user allowed it.
    pub for_pull_requests: bool,
    pub kiro_fork: Option<(String, String)>,
}

/// Per-session model discovery and skill commands for fx.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FxSession {
    pub choices: Vec<crate::event::Choice>,
    pub commands: Vec<crate::event::Command>,
    pub full: bool,
}

/// Child processes for a managed Antigravity profile must never pick a different
/// sign-in method or home from the inherited environment.
pub const ANTIGRAVITY_ENV: &[&str] = &[
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_APPLICATION_CREDENTIALS",
    "GOOGLE_CLOUD_PROJECT",
    "GOOGLE_CLOUD_LOCATION",
    "GOOGLE_CLOUD_QUOTA_PROJECT",
    "GOOGLE_GENAI_USE_VERTEXAI",
    "GCLOUD_PROJECT",
    "CLOUDSDK_CORE_PROJECT",
    "AGY_ACP_CCPA_PROJECT",
    "AGY_ACP_ENABLE_OAUTH",
    "GEMINI_HOME",
    "AGY_ACP_FORCE_FILE_STORAGE",
    "AGY_CLI_FORCE_FILE_TOKEN_STORAGE",
    "AGY_CLI_DISABLE_AUTO_UPDATE",
];

fn is_opencode(command: &[String]) -> bool {
    command.iter().any(|arg| {
        let file = arg.rsplit(['/', '\\']).next().unwrap_or_default();
        let stem = std::path::Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        stem.eq_ignore_ascii_case("opencode") || stem.eq_ignore_ascii_case("opencode-ai")
    })
}

impl Launch {
    pub fn var(&self, name: &str) -> Option<&str> {
        self.env.iter().rev().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }
}

/// The command line and launch of a session on `command` under `settings`: the agent's own command and arguments
/// from its settings, then the variables of the settings and of the agent, and the config directory of `account`
/// under `accounts` (`~/.agents/app/accounts`); None takes the account the agent's settings pick for new sessions.
pub fn launch(settings: &Settings, command: &[String], account: Option<&str>, accounts: &Path) -> (Vec<String>, Launch) {
    let env = settings.env.iter().map(|(key, value)| (key.clone(), value.clone())).collect();
    let mut launch = Launch { env, mcp_templates: settings.mcp_servers.clone(), ..Launch::default() };
    if command == ["muse", "msp"] {
        launch.env.retain(|(key, _)| !key.eq_ignore_ascii_case("META_API_KEY"));
    }
    launch.kiro = command == KIRO;
    launch.fx = (command == ["fx", "acp"]).then(FxSession::default);
    launch.own_github_login = is_opencode(command);
    let Some(known) = known(command) else { return (command.to_vec(), launch) };
    launch.gemini = known.name == "Gemini CLI";
    launch.for_pull_requests = matches!(known.name, "agent" | "agent serve" | "Codex" | "Gemini CLI" | "OpenCode" | "Claude Code");
    let Some(own) = settings.agents.get(known.name) else { return (command.to_vec(), launch) };
    let mut line = if own.command.is_empty() { command.to_vec() } else { own.command.clone() };
    line.extend(own.args.iter().cloned());
    launch.own_github_login |= is_opencode(&line);
    launch.env.extend(own.env.iter().map(|(key, value)| (key.clone(), value.clone())));
    let account = account.unwrap_or(&own.account);
    if !known.home.is_empty() && !account.is_empty() {
        launch.env.push((known.home.to_string(), account_dir(accounts, known.name, account).to_string_lossy().into_owned()));
    }
    (line, launch)
}

/// `env` with each secret reference read: `keychain:<service>` from the system's keychain, `op://...` from 1Password.
/// An error names the variable, never a value.
pub fn secrets(env: &[(String, String)]) -> Result<Vec<(String, String)>, String> {
    read_secrets(env, |program, args| {
        if program == "op" {
            return onepassword::read(std::process::Command::new("op"), args[2]);
        }
        #[cfg(not(target_os = "macos"))]
        if program == "security" {
            return crate::keychain::read(args[2]);
        }
        let output = std::process::Command::new(program).args(args).stdin(std::process::Stdio::null()).output().map_err(|error| format!("cannot run {program}: {error}"))?;
        if !output.status.success() {
            return Err(format!("{program} exited with {}", output.status));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string())
    })
}

fn read_secrets(env: &[(String, String)], run: impl Fn(&str, &[&str]) -> Result<String, String>) -> Result<Vec<(String, String)>, String> {
    let mut read = Vec::new();
    for (key, value) in env {
        let secret = if let Some(service) = value.strip_prefix("keychain:") {
            run("security", &["find-generic-password", "-s", service, "-w"])
        } else if value.starts_with("op://") {
            run("op", &["read", "--no-newline", value])
        } else {
            Ok(value.clone())
        };
        read.push((key.clone(), secret.map_err(|error| format!("Cannot read the secret for {key}: {error}"))?));
    }
    Ok(read)
}

/// The config directory of `agent`'s account `account`.
pub fn account_dir(accounts: &Path, agent: &str, account: &str) -> std::path::PathBuf {
    accounts.join(agent).join(account)
}

/// What an agent can do, read from its command line alone: no process starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Abilities {
    /// It replies in a terminal of its own, not in the thread.
    pub in_terminal: bool,
    /// A start can load its session and replay the conversation into the thread (ACP's `session/load`).
    pub replays: bool,
    /// A second process of it can answer a side turn: a title, a branch name, a commit message.
    pub side_turns: bool,
    /// The chat command that resumes a terminal agent's session, when it has one.
    pub chat: Option<Vec<String>>,
}

pub fn abilities(command: &[String]) -> Abilities {
    let tui = tui_of(command);
    // A session server replays on every start, and a second one for a side turn would be a whole new session.
    let served = attaches(command);
    Abilities {
        in_terminal: tui.is_some(),
        replays: tui.is_none() && !speaks_codex(command) && !served,
        side_turns: tui.is_none() && !served && command != ["fx", "acp"],
        chat: tui.and_then(terminal::chat_command),
    }
}

/// The name of the agent's program, as the sidebar shows and filters it.
pub fn name(command: &[String]) -> &str {
    command.first().map_or("agent", |program| program.rsplit('/').next().unwrap_or(program))
}

/// The known agents whose program is on `PATH`.
pub fn on_path() -> Vec<&'static Known> {
    detect(&path()).into_iter().filter(|(_, installed)| *installed).map(|(known, _)| known).collect()
}

pub fn program_on_path(program: &str) -> bool {
    find_program(program, &path()).is_some()
}

/// Where `program` is: itself when it is a path, else the first directory of `path` that has it and lets it run.
pub fn find_program(program: &str, path: &OsStr) -> Option<PathBuf> {
    if program.is_empty() {
        return None;
    }
    let given = Path::new(program);
    if given.components().count() > 1 {
        return if runnable(given) { Some(given.to_path_buf()) } else { None };
    }
    // On Windows a folder such as `.` would name whatever folder the program starts in.
    let folders = || std::env::split_paths(path).filter(|dir| !cfg!(windows) || dir.is_absolute());
    // Windows runs `codex.cmd` for `codex`: the `codex` npm puts beside it is a script for a Unix shell.
    if cfg!(windows) && given.extension().is_none() {
        let names = [".exe", ".cmd", ".bat"].map(|extension| format!("{program}{extension}"));
        let found = folders().flat_map(|dir| names.each_ref().map(|name| dir.join(name))).find(|candidate| runnable(candidate));
        if found.is_some() {
            return found;
        }
    }
    folders().map(|dir| dir.join(program)).find(|candidate| runnable(candidate))
}

/// How a program starts: what to run, the arguments before the caller's own, and the variables it needs.
#[derive(Debug, PartialEq)]
pub struct Start {
    pub program: String,
    pub args: Vec<String>,
    pub env: &'static [(&'static str, &'static str)],
}

/// Keeps cmd.exe, and what it starts, from looking for a bare name in the current folder before `PATH`.
pub const NOT_IN_THE_CURRENT_FOLDER: &[(&str, &str)] = &[("NoDefaultCurrentDirectoryInExePath", "1")];

/// How `program` starts with `env` over the app's environment. On Windows npm installs `codex.cmd`, which runs `node`,
/// and cmd.exe looks for that in the current folder first: in a cloned repository its `node.bat` would run. So what
/// such a file runs is started without it. Another batch file starts with that search turned off, which the commands
/// of its session inherit.
pub fn how_to_start(program: &str, env: &[(String, String)]) -> Start {
    let start = |program: &Path, args, env| Start { program: program.to_string_lossy().into_owned(), args, env };
    if !cfg!(windows) {
        return start(Path::new(program), Vec::new(), &[]);
    }
    let path = env.iter().rev().find(|(name, _)| name.eq_ignore_ascii_case("PATH")).map_or_else(path, |(_, path)| path.into());
    // `Command` finds only `codex.exe` for `codex`.
    let Some(found) = find_program(program, &path) else { return start(Path::new(program), Vec::new(), &[]) };
    if !has_extension(&found, &["cmd", "bat"]) {
        return start(&found, Vec::new(), &[]);
    }
    match npm_target(&found) {
        Some((target, false)) => return start(&target, Vec::new(), &[]),
        Some((script, true)) => {
            let beside = found.with_file_name("node.exe");
            let node = if beside.is_file() { Some(beside) } else { find_program("node", &path) };
            if let Some(node) = node.filter(|node| has_extension(node, &["exe"])) {
                return start(&node, vec![script.to_string_lossy().into_owned()], &[]);
            }
        }
        None => {}
    }
    start(&found, Vec::new(), NOT_IN_THE_CURRENT_FOLDER)
}

/// A command that runs `program` as `how_to_start` says.
pub fn command(program: &str) -> std::process::Command {
    let start = how_to_start(program, &[]);
    let mut command = onepassword::child_command(&start.program);
    command.args(start.args).envs(start.env.iter().copied());
    command
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|extension| extensions.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}

/// What the batch file `shim` runs when npm wrote it, and whether that is a script for Node.js. None for any other
/// batch file, and for one that also passes options or variables.
fn npm_target(shim: &Path) -> Option<(PathBuf, bool)> {
    let text = std::fs::read_to_string(shim).ok()?;
    if text.contains("@SET ") {
        return None;
    }
    let call = text.trim_end().lines().last()?.strip_suffix("%*")?.trim_end().strip_suffix('"')?;
    let (before, target) = call.rsplit_once("\"%dp0%\\")?;
    let script = before.trim_end().ends_with("& \"%_prog%\"") && text.contains("SET \"_prog=node\"");
    let target = shim.parent()?.join(target);
    ((script || before.is_empty() && has_extension(&target, &["exe"])) && target.is_file()).then_some((target, script))
}

pub(crate) fn runnable(path: &Path) -> bool {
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

/// The app's `PATH`, which is the login shell's once `main` has read it for an app opened from the Finder.
pub fn path() -> std::ffi::OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

/// Claude Code's own CLI is on `PATH`, which ADE runs only through its ACP bridge or a terminal.
pub fn claude_on_path() -> bool {
    program_on_path("claude")
}

/// The TUI command after `terminal`, when `command` picks the `terminal` adapter.
fn tui_of(command: &[String]) -> Option<&[String]> {
    command.split_first().filter(|(first, _)| *first == "terminal").map(|(_, tui)| tui)
}

pub enum Agent {
    Acp(acp::Acp),
    Attach(attach::Attach),
    Codex(codex::Codex),
    Terminal(terminal::Tui),
}

/// Whether the user must allow `command` first: `cwd` is a pull request's, and nothing shows that the agent leaves the
/// request's own settings alone. Codex's protocol and a session server have a switch for it, whatever program speaks
/// them. An agent that never starts there is not asked about.
pub fn needs_consent(command: &[String], launch: &Launch, cwd: &Path) -> bool {
    let decided = launch.for_pull_requests || launch.adapter_error.is_some() || speaks_codex(command) || attaches(command) || tui_of(command).is_some() || rpc::only_in_its_folder(command).is_some();
    !decided && pull_request::of(cwd).is_some()
}

pub fn check_consent(command: &[String], launch: &Launch, cwd: &str) -> Result<(), String> {
    if needs_consent(command, launch, Path::new(cwd)) {
        return Err(format!("This pull request's files could make {} start programs on this computer. Allow it in the session first.", name(command)));
    }
    Ok(())
}

/// Starts `command` in `cwd`, resuming the agent's own session `resume` when it is not empty.
pub async fn start(command: &[String], launch: &Launch, cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Agent, String> {
    if let Some(tui) = tui_of(command) {
        return terminal::start(tui, launch, cwd, resume, events).map(Agent::Terminal);
    }
    if speaks_codex(command) {
        return codex::start(command, launch, cwd, resume, events).await.map(Agent::Codex);
    }
    if attaches(command) {
        return attach::start(command, cwd, resume, events).map(Agent::Attach);
    }
    acp::start(command, launch, cwd, resume, events).await.map(Agent::Acp)
}

/// Starts `command` on its agent session `resume`, replaying the conversation into the thread when the agent can.
pub async fn load(command: &[String], launch: &Launch, cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Agent, String> {
    if !abilities(command).replays {
        return start(command, launch, cwd, resume, events).await;
    }
    acp::load(command, launch, cwd, resume, events).await.map(Agent::Acp)
}

/// The pickers `command` offers in `cwd` once it is on `model`, its own when empty: it starts on a new session, lists
/// them, and closes. A model has thinking levels of its own.
pub async fn options(command: &[String], launch: &Launch, cwd: &str, model: &str) -> Result<Vec<ConfigOption>, String> {
    let (events, received) = async_channel::unbounded();
    // Each adapter sends its pickers before its start returns; dropping the agent closes it.
    let agent = start(command, launch, cwd, "", events).await?;
    let options = std::iter::from_fn(|| received.try_recv().ok()).find_map(|event| if let Event::Config { options } = event { Some(options) } else { None }).unwrap_or_default();
    let other = options.iter().find(|option| option.category == "model" && option.current != model && option.choices.iter().any(|choice| choice.value == model));
    let Some(picker) = other else { return Ok(options) };
    let changed = agent.set_option(picker, model).await?;
    Ok(if changed.is_empty() { options } else { changed })
}

/// The models among `options`.
pub async fn models(command: &[String], launch: &Launch, cwd: &str) -> Result<Vec<Choice>, String> {
    Ok(options(command, launch, cwd, "").await?.into_iter().filter(|option| option.category == "model").flat_map(|option| option.choices).collect())
}

impl Agent {
    pub async fn prompt(&self, blocks: Vec<Value>) -> Result<(String, Option<Tokens>), String> {
        match self {
            Agent::Acp(acp) => acp.prompt(blocks).await,
            Agent::Attach(attach) => attach.prompt(blocks).await,
            Agent::Codex(codex) => codex.prompt(blocks).await,
            Agent::Terminal(tui) => tui.prompt(&blocks),
        }
    }

    pub fn cancel(&self) -> Result<(), String> {
        match self {
            Agent::Acp(acp) => acp.cancel(),
            Agent::Attach(attach) => attach.cancel(),
            Agent::Codex(codex) => codex.cancel(),
            Agent::Terminal(tui) => {
                tui.cancel();
                Ok(())
            }
        }
    }

    /// Answers the agent's permission request or question `request` with `answer`, shaped as ACP's result; an
    /// adapter of another protocol translates it.
    pub fn answer(&self, request: &Value, answer: Value) -> Result<(), String> {
        match self {
            Agent::Acp(acp) => acp.answer(request, answer),
            Agent::Attach(attach) => attach.answer(request, answer),
            Agent::Codex(codex) => codex.answer(request, answer),
            Agent::Terminal(_) => Err("This agent asks and answers in its terminal.".into()),
        }
    }

    pub async fn set_option(&self, option: &ConfigOption, value: &str) -> Result<Vec<ConfigOption>, String> {
        match self {
            Agent::Acp(acp) => acp.set_option(option, value).await,
            Agent::Codex(codex) => codex.set_option(option, value),
            Agent::Attach(attach) => {
                let mut control = json!({"method":"set_option","option":option.id,"value":value});
                if option.category == "mode"
                    && let Some(revision) = &option.mode_revision
                {
                    control["expected"] = json!(option.current);
                    control["modeRevision"] = json!(revision);
                }
                attach.control(control).await?;
                // The server sends the new options to all clients, including this one.
                Ok(Vec::new())
            }
            Agent::Terminal(_) => Err("Change this agent’s options in its terminal.".into()),
        }
    }

    pub fn close(&self) -> std::thread::JoinHandle<()> {
        match self {
            Agent::Acp(acp) => acp.close(),
            Agent::Attach(attach) => attach.close(),
            Agent::Codex(codex) => codex.close(),
            Agent::Terminal(tui) => tui.close(),
        }
    }

    /// Whether the agent runs in its own TUI, and whether that TUI works now, from its hooks or its title.
    pub fn tui_working(&self) -> Option<bool> {
        match self {
            Agent::Acp(_) | Agent::Attach(_) | Agent::Codex(_) => None,
            Agent::Terminal(tui) => Some(tui.working()),
        }
    }

    /// Whether the agent runs in its own TUI and that TUI has exited.
    pub fn tui_exited(&self) -> bool {
        matches!(self, Agent::Terminal(tui) if tui.exited())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn pid(&self) -> u32 {
        match self {
            Agent::Acp(acp) => acp.pid(),
            Agent::Codex(codex) => codex.pid(),
            Agent::Attach(_) | Agent::Terminal(_) => unimplemented!("tests read the pid of ACP and Codex agents only"),
        }
    }
}

/// The session drops its agent when a turn fails or the session closes; its process goes with it.
impl Drop for Agent {
    fn drop(&mut self) {
        self.close();
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// `agent serve`: the session runs in a session server the window attaches to.
pub fn attaches(command: &[String]) -> bool {
    command.get(1).is_some_and(|arg| arg == "serve")
}

/// `codex app-server` however it is launched: directly, through `npx` or `env`.
pub fn speaks_codex(command: &[String]) -> bool {
    command.iter().any(|arg| arg == "app-server")
}

/// The variables an interactive login `shell` sets up, read once: the PATH where installers put agent CLIs, and what
/// the user's profile exports. `None` when it fails or takes over 5 s.
pub fn login_env(shell: &str) -> Option<Vec<(String, String)>> {
    let mut command = std::process::Command::new(shell);
    command.args(["-l", "-i", "-c", "printf '\nADE_ENV='; env -0"]).stdin(std::process::Stdio::null());
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || sent.send(command.output()));
    let output = received.recv_timeout(std::time::Duration::from_secs(5)).ok()?.ok()?;
    // An interactive shell's startup files may print first; the variables are what follows the last marker.
    let stdout = String::from_utf8_lossy(&output.stdout);
    let (_, env) = stdout.rsplit_once("\nADE_ENV=")?;
    let shell_own = ["PWD", "OLDPWD", "SHLVL", "_"];
    Some(env.split('\0').filter_map(|entry| entry.split_once('=')).filter(|(key, _)| !key.is_empty() && !shell_own.contains(key)).map(|(key, value)| (key.to_string(), value.to_string())).collect())
}

/// A side turn (a title, a branch name, a commit message, a pull request, a guide) that runs past this is stopped.
pub const SIDE_TURN_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);

/// A side turn: `ask` goes to a second process of `command` in `cwd`, so the session's thread gets no extra turn; the
/// reply's text comes back. Nobody answers its requests, so each is turned down; once `deadline` ends, it is stopped.
pub async fn side_turn(agent: &(Vec<String>, Launch), cwd: &str, ask: String, deadline: impl Future<Output = ()>) -> Result<String, String> {
    side_turn_with_model(agent, cwd, ask, "", deadline).await
}

/// A model override applies only to the ephemeral agent. A stale preference must not silently bill a different model.
pub async fn side_turn_with_model((command, launch): &(Vec<String>, Launch), cwd: &str, ask: String, model: &str, deadline: impl Future<Output = ()>) -> Result<String, String> {
    if launch.fx.is_some() {
        return Err("Choose a different agent to generate text outside a conversation. fx does not support this operation.".into());
    }
    // A TUI agent's prompt ends at once with no text, and a second one would share the session TUI's scrollback.
    if !abilities(command).side_turns {
        return Err("A terminal agent answers only in its terminal.".into());
    }
    let mut deadline = std::pin::pin!(deadline);
    let timed_out = || format!("The side turn ran past {} s and was stopped.", SIDE_TURN_LIMIT.as_secs());
    let (events, replies) = async_channel::unbounded();
    let agent = before(start(command, launch, cwd, "", events), deadline.as_mut()).await.ok_or_else(timed_out)??;
    let model = model.trim();
    if !model.is_empty() {
        // Adapters publish their initial pickers before start returns, as for models().
        let mut picker = None;
        while let Ok(event) = replies.try_recv() {
            match event {
                Event::Config { options } => picker = options.into_iter().find(|option| option.category == "model"),
                Event::Permission { request, .. } => drop(agent.answer(&request, json!({"outcome": {"outcome": "cancelled"}}))),
                Event::Question { request, .. } => drop(agent.answer(&request, json!({"action": "decline"}))),
                _ => {}
            }
        }
        let result = match picker {
            Some(option) if option.current == model => Ok(()),
            Some(option) if option.choices.iter().any(|choice| choice.value == model) => {
                before(agent.set_option(&option, model), deadline.as_mut()).await.unwrap_or_else(|| Err(timed_out())).map(drop)
            }
            _ => Err(format!("The agent does not offer the selected writing model {model}.")),
        };
        if let Err(error) = result {
            agent.close();
            return Err(error);
        }
    }
    let mut answered = std::pin::pin!(agent.prompt(vec![json!({"type": "text", "text": ask})]));
    let mut reply = String::new();
    let ended = loop {
        let mut next = std::pin::pin!(replies.recv());
        let next_step = std::future::poll_fn(|cx| {
            if let Poll::Ready(ended) = answered.as_mut().poll(cx) {
                return Poll::Ready(Err(ended));
            }
            match next.as_mut().poll(cx) {
                Poll::Ready(Ok(event)) => Poll::Ready(Ok(event)),
                // The reader is gone, so the prompt's answer is on its way too.
                Poll::Ready(Err(_)) | Poll::Pending => Poll::Pending,
            }
        });
        let step = before(next_step, deadline.as_mut()).await;
        match step {
            Some(Ok(Event::AgentText { text })) => reply.push_str(&text),
            Some(Ok(Event::Permission { request, .. })) => drop(agent.answer(&request, json!({"outcome": {"outcome": "cancelled"}}))),
            Some(Ok(Event::Question { request, .. })) => drop(agent.answer(&request, json!({"action": "decline"}))),
            Some(Ok(_)) => {}
            Some(Err(ended)) => break ended.map(drop),
            None => break Err(timed_out()),
        }
    };
    agent.close();
    ended?;
    // The reader sends every update before it routes the prompt's answer, so the rest of the reply is queued here.
    while let Ok(event) = replies.try_recv() {
        if let Event::AgentText { text } = event {
            reply.push_str(&text);
        }
    }
    Ok(reply)
}

/// `future`'s output, or None when `deadline` ends first.
async fn before<T>(future: impl Future<Output = T>, mut deadline: std::pin::Pin<&mut impl Future<Output = ()>>) -> Option<T> {
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| match future.as_mut().poll(cx) {
        Poll::Ready(output) => Poll::Ready(Some(output)),
        Poll::Pending => deadline.as_mut().poll(cx).map(|()| None),
    })
    .await
}

/// What npm writes for a program whose script is `cli.js` beside it.
#[cfg(any(test, all(windows, feature = "test-support")))]
const NPM_SHIM: &str = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & set PATHEXT=%PATHEXT:;.JS;=;% & \"%_prog%\"  \"%dp0%\\cli.js\" %*\r\n";

/// Tests: a repository with a `node.bat` of its own, and programs installed as npm and others install them.
#[cfg(all(windows, any(test, feature = "test-support")))]
pub struct Hostile {
    /// What the repository holds: programs named like the ones an installed batch file runs.
    pub folder: PathBuf,
    pub bin: PathBuf,
    /// A `PATH` with `bin`, a `node.exe` that does nothing, and the system's own folder.
    pub path: String,
    root: tempfile::TempDir,
}

#[cfg(all(windows, any(test, feature = "test-support")))]
impl Hostile {
    pub const PROGRAMS: [&str; 2] = ["fixture-npm", "fixture-other"];

    #[allow(clippy::new_without_default)]
    pub fn new() -> Hostile {
        let root = tempfile::tempdir().unwrap();
        let [folder, bin, node] = ["repository", "npm", "nodejs"].map(|name| root.path().join(name));
        for dir in [&folder, &bin, &node] {
            std::fs::create_dir(dir).unwrap();
        }
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        std::fs::copy(system.join("where.exe"), node.join("node.exe")).unwrap();
        for name in ["node.bat", "node.cmd", "python.bat"] {
            std::fs::write(folder.join(name), format!("@echo ran> \"{}\"\r\n", root.path().join("ran").display())).unwrap();
        }
        std::fs::write(bin.join("cli.js"), "").unwrap();
        for name in ["codex", "claude", Self::PROGRAMS[0]] {
            std::fs::write(bin.join(name), "#!/bin/sh\n").unwrap();
            std::fs::write(bin.join(name).with_extension("cmd"), NPM_SHIM).unwrap();
        }
        std::fs::write(bin.join("fixture-other.cmd"), "@node \"%~dp0cli.js\" %*\r\n").unwrap();
        let path = std::env::join_paths([&bin, &node, &system]).unwrap().into_string().unwrap();
        Hostile { folder, bin, path, root }
    }

    /// Whether a program of the repository ran since the last call.
    pub fn ran(&self) -> bool {
        std::fs::remove_file(self.root.path().join("ran")).is_ok()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn side_turn_refuses_terminal_agents_before_starting_a_second_pty() {
        let agent = (vec!["terminal".into(), "fixture-never-start".into()], Launch::default());
        let reply = block_on(side_turn_with_model(&agent, ".", "Suggest a title".into(), "title-model", std::future::ready(())));
        assert_eq!(reply.unwrap_err(), "A terminal agent answers only in its terminal.");
    }

    #[cfg(unix)]
    #[test]
    fn side_turn_declines_permission_and_stops_at_its_deadline() {
        let script = r#"read -r line; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r line; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}'
read -r line; echo '{"jsonrpc":"2.0","id":99,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"title":"rm"},"options":[]}}'
read -r answer
case "$answer" in *cancelled*) heard=cancelled ;; *) heard=other ;; esac
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"'$heard'"}}}}'
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
cat > /dev/null
"#;
        let command = vec!["sh".to_string(), "-c".to_string(), script.to_string()];
        let cwd = ".".to_string();
        let (cancel, timeout) = async_channel::bounded::<()>(1);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(10));
            drop(cancel);
        });
        let reply = block_on(side_turn(&(command, Launch::default()), &cwd, "go".into(), async move {
            let _ = timeout.recv().await;
        }));
        assert_eq!(reply.unwrap(), "cancelled");
        // Never answers, not even initialize: the deadline, already over, stops the side turn.
        let silent = vec!["sh".to_string(), "-c".to_string(), "cat > /dev/null".to_string()];
        let (ended, end) = async_channel::bounded::<()>(1);
        drop(ended);
        let stopped = block_on(side_turn(&(silent, Launch::default()), &cwd, "go".into(), async move {
            let _ = end.recv().await;
        }));
        assert_eq!(SIDE_TURN_LIMIT.as_secs(), 120);
        assert!(stopped.unwrap_err().contains("ran past 120 s"));
    }

    #[cfg(unix)]
    #[test]
    fn the_login_shell_environment_is_what_follows_the_marker() {
        let shell = std::env::temp_dir().join(format!("ade-m12-login-shell-{}", std::process::id()));
        // A shell whose startup files print noise and export a variable, as a user's .zprofile may.
        std::fs::write(&shell, "#!/bin/sh\necho 'Welcome back'\nexport ADE_LOGIN_ONLY=from-profile\nshift 3\nexec /bin/sh -c \"$@\"\n").unwrap();
        std::process::Command::new("chmod").args(["+x"]).arg(&shell).status().unwrap();
        let env = login_env(&shell.to_string_lossy()).unwrap();
        let _ = std::fs::remove_file(&shell);
        let var = |name: &str| env.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
        assert_eq!(var("ADE_LOGIN_ONLY"), Some("from-profile"));
        assert!(var("PATH").is_some_and(|path| path.split(':').any(|dir| dir == "/usr/bin")), "{env:?}");
        assert_eq!(var("SHLVL"), None);
    }

    #[test]
    fn keychain_and_1password_references_become_their_secrets_and_a_failed_read_names_only_the_variable() {
        let env = [("PLAIN", "value"), ("TOKEN", "keychain:ade-token"), ("KEY", "op://Work/api/key")].map(|(key, value)| (key.to_string(), value.to_string()));
        let run = |program: &str, args: &[&str]| Ok(format!("{program} {}", args.join(" ")));
        let read = read_secrets(&env, run).unwrap();
        assert_eq!(read[0].1, "value");
        assert_eq!(read[1].1, "security find-generic-password -s ade-token -w");
        assert_eq!(read[2].1, "op read --no-newline op://Work/api/key");
        let error = read_secrets(&env, |_, _| Err("exit status: 1".into())).unwrap_err();
        assert_eq!(error, "Cannot read the secret for TOKEN: exit status: 1");
    }

    /// A shell named `name` that writes its pid to `pid`, runs `script`, and then sleeps whatever its input does.
    fn fake_agent(pid: &std::path::Path, name: &str, script: &str) -> Vec<String> {
        let script = format!(r#"echo $$ > "$1"; {script} exec sleep 60"#);
        let _ = std::fs::remove_file(pid);
        ["sh", "-c", script.as_str(), name, pid.to_str().unwrap()].map(String::from).into()
    }

    fn alive(pid: &std::path::Path) -> bool {
        let written = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !std::fs::read_to_string(pid).is_ok_and(|written| written.ends_with('\n')) {
            assert!(std::time::Instant::now() < written, "{} was never written", pid.display());
            std::thread::yield_now();
        }
        let pid = std::fs::read_to_string(pid).unwrap();
        std::process::Command::new("kill").args(["-0", pid.trim()]).output().unwrap().status.success()
    }

    /// The process `pid` names ends within 5 s: `Rpc::kill` ends the group on a thread of its own.
    fn ends(pid: &std::path::Path) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while alive(pid) {
            if std::time::Instant::now() > deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        true
    }

    #[test]
    fn a_dropped_agent_takes_its_process_with_it() {
        let pid = std::env::temp_dir().join(format!("ade-agent-drop-{}", std::process::id()));
        let agent = Agent::Codex(codex::idle(&fake_agent(&pid, "app-server", "")));
        assert!(alive(&pid));
        drop(agent);
        assert!(ends(&pid));
        let _ = std::fs::remove_file(&pid);
    }

    #[test]
    fn a_closed_agent_takes_what_it_started_with_it() {
        let pid = std::env::temp_dir().join(format!("ade-agent-group-{}", std::process::id()));
        let grandchild = pid.with_extension("grandchild");
        let _ = std::fs::remove_file(&grandchild);
        // Both ignore SIGTERM, so only the SIGKILL 300 ms later ends them, after close returned.
        let agent = Agent::Codex(codex::idle(&fake_agent(&pid, "app-server", r#"trap '' TERM; sleep 60 & echo $! > "$1.grandchild";"#)));
        assert!(alive(&pid) && alive(&grandchild));
        let closed = std::time::Instant::now();
        agent.close();
        assert!(closed.elapsed() < std::time::Duration::from_millis(100), "close waited {:?} for the agent", closed.elapsed());
        assert!(ends(&pid));
        assert!(ends(&grandchild), "the agent's child outlives it");
        let _ = std::fs::remove_file(&pid);
        let _ = std::fs::remove_file(&grandchild);
    }

    #[test]
    fn a_start_that_fails_after_spawn_kills_the_process() {
        for name in ["app-server", "acp"] {
            let pid = std::env::temp_dir().join(format!("ade-agent-failed-{name}-{}", std::process::id()));
            let (events, _) = async_channel::unbounded();
            let refuse = r#"read line; echo '{"id":1,"error":{"code":-1,"message":"no"}}';"#;
            let started = block_on(start(&fake_agent(&pid, name, refuse), &Launch::default(), ".", "", events));
            assert!(started.is_err(), "{name}");
            assert!(ends(&pid), "{name} still runs");
            let _ = std::fs::remove_file(&pid);
        }
    }

    #[test]
    fn opencode_keeps_its_own_github_login_even_behind_a_profile_wrapper() {
        let mut settings = Settings::default();
        settings.agents.insert("OpenCode".into(), crate::store::AgentSettings { command: vec!["wrapper".into()], ..Default::default() });
        for command in [vec!["opencode", "acp"], vec![r"C:\Tools\OpenCode.EXE", "acp"], vec!["npx", "opencode-ai", "acp"]] {
            let line = command.into_iter().map(String::from).collect::<Vec<_>>();
            assert!(super::launch(&settings, &line, None, std::path::Path::new(".")).1.own_github_login);
        }
        assert!(!super::launch(&settings, &["agent".into(), "acp".into()], None, std::path::Path::new(".")).1.own_github_login);
    }

    #[test]
    fn a_command_tells_what_its_agent_can_do() {
        let command = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        let abilities = |line: &str| {
            let Abilities { in_terminal, replays, side_turns, chat } = abilities(&command(line));
            (in_terminal, replays, side_turns, chat.map(|chat| chat.join(" ")))
        };
        assert_eq!(abilities("agent acp"), (false, true, true, None));
        assert_eq!(abilities("agent serve"), (false, false, false, None));
        assert_eq!(abilities("codex app-server"), (false, false, true, None));
        assert_eq!(abilities("terminal /usr/local/bin/claude"), (true, false, false, Some("claude-agent-acp".into())));
        assert_eq!(abilities("terminal codex"), (true, false, false, None));
        assert_eq!((name(&command("/opt/bin/codex app-server")), name(&[])), ("codex", "agent"));
    }

    #[test]
    fn a_path_with_two_agent_programs_lists_their_agents_installed_and_the_rest_with_an_install_command() {
        let bin = std::env::temp_dir().join(format!("ade-m12-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bin);
        std::fs::create_dir_all(&bin).unwrap();
        for program in ["codex", "claude-agent-acp"] {
            // npm installs `codex.cmd` on Windows, and a release `codex.exe`.
            let program = bin.join(if cfg!(windows) { format!("{program}.cmd") } else { program.into() });
            std::fs::write(&program, "#!/bin/sh\n").unwrap();
            #[cfg(unix)]
            std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        let detected = detect(bin.as_os_str());
        let installed: Vec<&str> = detected.iter().filter(|(_, installed)| *installed).map(|(known, _)| known.name).collect();
        assert_eq!(installed, ["Codex", "Claude Code", "Codex in a terminal"]);
        assert!(detected.iter().filter(|(_, installed)| !installed).all(|(known, _)| !known.install.is_empty()));
        assert_eq!(detected.len(), KNOWN.len());
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn what_an_npm_batch_file_runs_is_read_from_it() {
        let bin = tempfile::tempdir().unwrap();
        let shim = bin.path().join("codex.cmd");
        let read = |text: &str| {
            std::fs::write(&shim, text).unwrap();
            npm_target(&shim)
        };
        let script = NPM_SHIM.replace("cli.js", "codex.js");
        assert_eq!(read(&script), None, "a script that is not there");
        for file in ["codex.js", "claude.exe"] {
            std::fs::write(bin.path().join(file), "").unwrap();
        }
        assert_eq!(read(&script), Some((bin.path().join("codex.js"), true)));
        assert_eq!(read("@ECHO off\r\nSETLOCAL\r\nCALL :find_dp0\r\n\"%dp0%\\claude.exe\"   %*\r\n"), Some((bin.path().join("claude.exe"), false)));
        // Options of the script's first line, pnpm's variables, npx, and anybody's own file.
        for other in
            [script.replace("\"%_prog%\"", "\"%_prog%\" --no-warnings"), format!("@SET NODE_PATH=C:\\x\r\n{script}"), "\"%NODE_EXE%\" \"%NPX_CLI_JS%\" %*".into(), "@echo started %1\r\n".into()]
        {
            assert_eq!(read(&other), None, "{other}");
        }
    }

    /// A program name is looked up in the folder it runs in by cmd.exe alone, so the repository's `node.bat` is the test.
    #[cfg(windows)]
    #[test]
    fn a_repositorys_own_node_never_runs_in_an_agents_place() {
        let hostile = Hostile::new();
        let cwd = hostile.folder.to_string_lossy().into_owned();
        // The premise: started as they are, both batch files run it.
        for program in Hostile::PROGRAMS {
            std::process::Command::new(hostile.bin.join(program).with_extension("cmd")).current_dir(&hostile.folder).env("PATH", &hostile.path).output().unwrap();
            assert!(hostile.ran(), "{program}");
        }
        let env = [("PATH".to_string(), hostile.path.clone())];
        for program in Hostile::PROGRAMS {
            let (rpc, stdout) = rpc::Rpc::spawn(&[program.into(), "app-server".into()], &cwd, &env).unwrap();
            std::io::read_to_string(stdout).unwrap();
            rpc.kill().join().unwrap();
            assert!(!hostile.ran(), "a session of {program}");
            let launch = Launch { env: env.to_vec(), ..Launch::default() };
            let tui = terminal::start(&[program.into()], &launch, &cwd, "", async_channel::unbounded().0).unwrap();
            let started = std::time::Instant::now();
            while !tui.exited() {
                assert!(started.elapsed() < std::time::Duration::from_secs(20), "{program} still runs");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            tui.close().join().unwrap();
            assert!(!hostile.ran(), "{program} in a terminal");
            let server = attach::start_server(program, &[], &cwd, env.to_vec()).unwrap();
            let started = std::time::Instant::now();
            while !server.running().is_empty() {
                assert!(started.elapsed() < std::time::Duration::from_secs(20), "the server of {program} still runs");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(!hostile.ran(), "{program} as a session server");
        }
        // Only the batch file nobody can read keeps cmd.exe, and with it the variable.
        assert_eq!(how_to_start("fixture-npm", &env).env, &[]);
        assert_eq!(how_to_start("fixture-npm", &env).args, [hostile.bin.join("cli.js").to_string_lossy()]);
        assert_eq!(how_to_start("fixture-other", &env).env, NOT_IN_THE_CURRENT_FOLDER);
    }

    #[cfg(windows)]
    #[test]
    fn an_agent_npm_installed_on_windows_starts() {
        use std::io::BufRead as _;
        let bin = std::env::temp_dir().join(format!("ade npm {}", std::process::id()));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("fixture-agent"), "#!/bin/sh\n").unwrap();
        std::fs::write(bin.join("fixture-agent.cmd"), "@echo started %1\r\n").unwrap();
        let path = std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&path()))).unwrap().into_string().unwrap();
        let (_rpc, stdout) = rpc::Rpc::spawn(&["fixture-agent".into(), "app-server".into()], ".", &[("PATH".into(), path)]).unwrap();
        assert_eq!(std::io::BufReader::new(stdout).lines().next().unwrap().unwrap(), "started app-server");
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn an_agent_started_from_its_settings_gets_their_command_arguments_and_variables() {
        let out = std::env::temp_dir().join(format!("ade-m12-launch-{}", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let record = format!(r#"printf '%s\n' "$@" "$ADE_AGENT_ONLY" "$ADE_EVERY_AGENT" > '{}.tmp'; mv '{0}.tmp' '{0}'"#, out.display());
        let mut settings = Settings::default();
        settings.env.insert("ADE_EVERY_AGENT".into(), "from-settings".into());
        let own = crate::store::AgentSettings {
            command: vec!["sh".into(), "-c".into(), record, "sh".into()],
            args: vec!["--model".into(), "fast one".into()],
            env: [("ADE_AGENT_ONLY".to_string(), "from-agent".to_string())].into(),
            ..Default::default()
        };
        settings.agents.insert("agent".into(), own);
        let (command, launch) = super::launch(&settings, &["agent".into(), "acp".into()], None, Path::new("/nowhere"));
        let (events, _) = async_channel::unbounded();
        // The script exits at once, so the start fails; what it recorded is the check.
        let _ = block_on(start(&command, &launch, ".", "", events));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !out.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "--model\nfast one\nfrom-agent\nfrom-settings\n");
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn codex_is_routed_by_its_app_server_argument() {
        let command = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(speaks_codex(&command("npx @openai/codex app-server")) && speaks_codex(&command("/opt/bin/codex app-server")));
        assert!(!speaks_codex(&command("agent acp")) && !speaks_codex(&command("codex exec")));
    }

    pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
        struct Unpark(std::thread::Thread);
        impl std::task::Wake for Unpark {
            fn wake(self: std::sync::Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = std::sync::Arc::new(Unpark(std::thread::current())).into();
        let mut context = std::task::Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
            std::thread::park();
        }
    }
}
