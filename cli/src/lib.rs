// settings::to_json's json! literal outgrows the default limit of 128.
#![recursion_limit = "512"]

mod acp;
mod agent;
mod api;
mod crew;
mod eval_reviewer;
mod handover;
mod headroom;
mod hook;
mod image;
#[cfg(target_os = "macos")]
mod large_blocks;
mod local_socket;
mod mcp;
mod message;
mod move_thread;
mod plugins;
mod process;
mod serve;
mod service;
mod settings;
mod spinner;
mod status;
mod tailnet;
mod tools;
mod tui;
mod update;
mod worktree;

use serde_json::Value;
use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::path::PathBuf;

use agent::permissions::{Decision, Mode};
use agent::{Agent, Event, Saved, Session, modes, prompt, snapshots, usage};
use api::Client;

#[cfg(target_os = "macos")]
#[global_allocator]
static ALLOCATOR: large_blocks::LargeBlocks = large_blocks::LargeBlocks;

const USAGE: &str = concat!(
    "agent v",
    env!("CARGO_PKG_VERSION"),
    r#"
Fast, native coding agent for the terminal.

agent starts an interactive session by default. Use `agent -p <message>` to run one noninteractive request.

Usage:
  agent [flags] [message...]
  agent <command> [...args]

Commands:
  attach [id]                 Return to a running session, or open a saved one; lists the running ones without an id
  connect --on host ...       Relay stdin and stdout to a session server on another computer, for ADE's window
  connect --sessions [--on host]  List this computer's or the selected host's running and saved sessions as JSON
  connect --workspace-write grant|revoke --session id --server pid
                              Grant or revoke filesystem:write here for the entire running session and current project
  serve --tailnet             Accept sessions from your other computers over Tailscale; needs "serve_tailnet": true,
                              which service install sets
  service install [--on host] Run serve --tailnet now and after every login, here or over ssh on host.
                              Set listener variables in ~/.agents/service.env, one KEY=VALUE per line.
                              Use service status, restart or uninstall to manage the listener.
  service protect [--undo] [--yes]
                              Protect the listener's manager from memory pressure on Linux with systemd.
                              --undo removes the protection. --yes confirms every proposed change.
  plugin install <name|path>  Copy a bundled plugin or a plugin directory into ~/.agents/plugins
  plugin update [name...]     Copy installed plugins again from their directories, or update bundled ones; all
                              when no name is given
  plugin remove <name>        Remove an installed plugin
  plugin list                 List bundled and installed plugins
  update [version]            Check for a newer release now and install it, or install that exact version.
                              --channel latest|pre-release looks there this once, --allow-downgrade lets it be older
                              than this one, --yes restarts the listener without asking. --unattended is --yes for
                              a caller without a terminal: it refuses to convert very large saved sessions.
                              --check only says whether there is a newer one
  doctor [--provider <p>]     Ping every saved account and show its limits; exits 1 if one fails
  eval-reviewer <cases.jsonl> Ask the auto-mode reviewer about saved tool calls and count the answers that match;
                              --runs <n> reviews per case (3), --model <id> another model; /eval-builder reviewer
                              writes the cases
  acp                         Serve the Agent Client Protocol on stdin and stdout, for editors like Zed
  acp --login                 Open /login, for an editor's terminal login
  hook <agent> <event>        Tell the ADE terminal this agent runs in whether it works or waits; for agent hooks
  status <text>               Show a short status on the ADE sidebar row of the session in this folder

Flags:
  --model <id>                Model id, e.g. claude-opus-5-5
  --thinking, --effort <level> off, minimal, low, medium, high, xhigh, max
  -p, --print                 Run the message, print the answer and exit
  --json                      Non-interactive: suppress streamed text and print one JSON summary
  --headless                  Run the message, print JSONL events (tool, session, usage, done, error)
  -c, --continue              Continue the latest session in this directory
  -r, --resume [id]           Open a session by id or id prefix, or pick one from the list
  --on <environment>          Run the session on one of your computers, local, or auto for the least loaded one
  --add-dir <path>            Also work in this directory; repeat for more, /workspace changes the list
  --no-session                Do not save the session
  --auto                      Let a reviewer model approve tool calls
  --full-access, --yolo       Run every tool call without asking
  --ask                       Ask before commands, file edits, URL fetches, subagents, MCP and plugin tools
  --accept-edits              Run edits in the workspace, ask before everything else
  --parent <id>               Run as a subagent of that session: linked to it, no Agent, Task*, web, AskUserQuestion, plan or worktree tools;
                              with --headless, stdin takes the task and later messages as JSON string lines
  --explore                   With --parent: only read and rg, no modes prompt
  --web                       With --parent: keep WebSearch, WebFetch and GetSearchContent
  --script                    With --headless --parent: the task is a Code script, run with no model
  --trust                     Trust this project for this run: load project settings, skills and prompts and run edit hooks
  --tools <a,b,...>           With acp, -p, --json or --headless: offer only these tools
  --account <p>=<name>        Use that saved account first for provider p, like a pin in /account
  -h, --help                  Display this help and exit
  --version                   Print the agent version and exit

Examples:
  agent
      Start a fresh interactive session

  agent -p "Explain the changes in this repository"
      Run one request, print the answer and exit

  agent -c
      Continue the latest session in this directory

  agent plugin list
      Show bundled and installed plugins

Run `/help` inside an interactive session for slash commands.

Learn more about agent:  https://agent.rokartur.com
Report a problem:        https://github.com/rokartur/agent/issues"#
);

#[derive(Default)]
struct Options {
    model: Option<String>,
    thinking: Option<String>,
    permission_mode: Option<Mode>,
    print: bool,
    json: bool,
    headless: bool,
    parent: Option<String>,
    explore: bool,
    /// With --headless --parent: the task on stdin is a Code script the parent allowed, run with no model.
    script: bool,
    /// With --parent: keep the web tools, which Workflow agents get.
    web: bool,
    /// --trust: load this project's `.agents` files and run its edit hooks for this run only.
    trust: bool,
    /// Provider and account name the parent uses, pinned for this run only.
    account: Option<(String, String)>,
    /// `agent acp`: serve the Agent Client Protocol instead of one run.
    acp: bool,
    /// `agent acp --login`: an editor's terminal login, the TUI on its /login panel.
    login: bool,
    /// `agent serve`: run the interactive session for the terminals that attach to it; `agent` starts it.
    serve: bool,
    /// --on: the environment the interactive session runs in, over `default_environment`.
    on: Option<String>,
    /// --tools: the only tools this run may call.
    tools: Option<Vec<String>>,
    save: bool,
    resume: Option<Resume>,
    prompt: Option<String>,
    /// --add-dir, repeatable: directories outside cwd the task also works in.
    add_dirs: Vec<String>,
    /// `agent serve` only: the directory a remote start asked for, which is not on this computer.
    missing_cwd: Option<PathBuf>,
    /// `agent serve` only: why `--on auto` started the session on this computer.
    placed: Option<String>,
    /// `agent serve` only: the address of the session that started this one with StartSession and gets its answers.
    started_by: Option<String>,
    /// `agent serve` only: delegate_task started it, so it unloads when idle like a session the user opened.
    delegated: bool,
    /// `agent serve` only: the session's name, in place of the one the model would give it.
    title: Option<String>,
}

enum Resume {
    Latest,
    Id(String),
    /// `--resume` without an id: a new session with the /resume list open.
    Pick,
}

pub(crate) fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| "HOME is not set.".into())
}

/// Prints the files outside the project at `dir` that its instruction files import, as the start-up question lists
/// them. ADE asks the same question in its settings.
fn external_imports_command(dir: &str) -> Result<(), String> {
    let (home, cwd) = (home()?, process::canonicalize(dir).map_err(|error| format!("Cannot read {dir}: {error}"))?);
    let settings = settings::load_in(&home, &cwd, false)?;
    println!("{}", serde_json::json!(agent::prompt::external_imports(&home.join(".agents"), &cwd, &settings)));
    Ok(())
}

/// One JSON row per saved account: its limits, what its key spent and whether the next session starts on it. ADE shows them.
fn account_usage_command() -> Result<(), String> {
    let home = home()?;
    let client = Client::new(&home)?;
    client.configure(&settings::load(&home)?);
    println!("{}", client.usage_report());
    Ok(())
}

fn doctor_command(args: &[String]) -> Result<(), String> {
    let provider = match args {
        [] => None,
        [flag, provider] if flag == "--provider" && (api::models::PROVIDERS.contains(&provider.as_str()) || settings::preset(provider).is_some()) => Some(provider.as_str()),
        _ => return Err(format!("Usage: agent doctor [--provider {}].", api::models::PROVIDERS.join("|"))),
    };
    let home = home()?;
    let client = Client::new(&home)?;
    client.configure(&settings::load(&home)?);
    let lines = client.doctor(provider);
    if lines.is_empty() {
        return Err("No saved account. Use /login.".into());
    }
    for line in &lines {
        println!("{}", line.as_ref().unwrap_or_else(|failed| failed));
    }
    let failed = lines.iter().filter(|line| line.is_err()).count();
    if failed > 0 { Err(format!("{failed} of {} accounts failed.", lines.len())) } else { Ok(()) }
}

fn update_command(args: &[String]) -> Result<(), String> {
    // Asked by the release that is about to install this one, from any build.
    if args == ["--check-store"] {
        update::print_store_format();
        return Ok(());
    }
    let request = update::Request::parse(args)?;
    if !update::enabled() {
        return Err("Only release builds update themselves. Rebuild from source instead.".into());
    }
    // `off` only stops the automatic check, so an explicit update with it follows stable releases.
    let home = home()?;
    let settings = settings::load(&home)?;
    let channel = settings.update_channel;
    let checking = spinner::Spinner::start();
    let target = update::resolve(&request, &channel, &|_| checking.set("Check for updates", String::new(), String::new()));
    checking.finish(target.is_ok());
    let target = target?;
    if request.check {
        println!(
            "{}",
            match target {
                Some(version) => format!("agent v{version} is available. Install it with agent update."),
                None => format!("agent v{} is up to date.", env!("CARGO_PKG_VERSION")),
            }
        );
        return Ok(());
    }
    let behind = service::installed(&home) && (target.is_some() || service::restart_pending(&home));
    let restart = behind && (request.yes || confirm_restart()?);
    let progress = spinner::Spinner::start();
    let download_started = std::cell::OnceCell::new();
    let installed = target.as_deref().map_or(Ok(()), |version| {
        update::install(&home, version, request.unattended, &|step| match step {
            update::Progress::Checking => {}
            update::Progress::Downloading { version, received, total } => {
                let elapsed = download_started.get_or_init(std::time::Instant::now).elapsed();
                progress.set(&format!("Download v{version}"), spinner::transfer(received, total, elapsed), spinner::mib(received));
            }
            update::Progress::Verifying => progress.set("Verify the download", String::new(), String::new()),
            update::Progress::Installing => progress.set("Replace the binary", String::new(), String::new()),
        })
    });
    let restarted = if installed.is_ok() && restart {
        progress.set("Restart the listener", String::new(), String::new());
        service::restart_if_installed(&home).map(drop)
    } else {
        Ok(())
    };
    progress.finish(installed.is_ok() && restarted.is_ok());
    let styled = std::io::stdout().is_terminal();
    let current = env!("CARGO_PKG_VERSION");
    installed?;
    match &target {
        Some(version) => println!(
            "\n{} {} → {}  {}",
            paint(styled, spinner::BOLD, "agent"),
            paint(styled, spinner::DIM, &format!("v{current}")),
            paint(styled, &format!("{}{}", spinner::BOLD, spinner::GREEN), &format!("v{version}")),
            paint(styled, spinner::DIM, &format!("{}/tag/v{version}", update::RELEASES)),
        ),
        None => println!("\n{} {} is up to date.", paint(styled, spinner::BOLD, "agent"), paint(styled, spinner::GREEN, &format!("v{current}"))),
    }
    if let Some(version) = target.filter(|version| settings.auto_update && update::follows(&channel) && update::is_newer(current, version)) {
        println!("The next start installs a newer release again. To stay on v{version}, set auto_update to false in ~/.agents/settings.json.");
    }
    if behind && !restart {
        service::leave_restart_pending(&home);
        println!("The listener still runs the release from before the update. Run agent service restart when you are ready.");
    }
    restarted
}

/// A script, or ADE, has nobody to ask, and a restart ends no session: the terminals attached from other computers
/// reconnect once.
fn confirm_restart() -> Result<bool, String> {
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return Ok(true);
    }
    eprint!("Restart the listener once the download is verified? Remote terminals reconnect once. [Y/n] ");
    let mut answer = String::new();
    let read = std::io::stdin().read_line(&mut answer).map_err(|e| format!("Cannot read the answer: {e}"))?;
    Ok(read > 0 && matches!(answer.trim().to_lowercase().as_str(), "" | "y" | "yes"))
}

fn paint(styled: bool, style: &str, text: &str) -> String {
    if styled { format!("{style}{text}{}", spinner::RESET) } else { text.to_string() }
}

/// One row per plugin, `✓ name  1.2.0 → 1.3.0  source`, with name and version in columns, then a count per outcome.
fn plugin_update_lines(updates: &[plugins::Update], home: &str, styled: bool) -> Vec<String> {
    use plugins::Outcome;
    if updates.is_empty() {
        return vec!["No plugins installed.".into()];
    }
    let mut rows = Vec::new();
    let (mut updated, mut newest, mut failed) = (0, 0, 0);
    for update in updates {
        let (mark, version, note) = match &update.outcome {
            Ok(Outcome::Copied { version, source }) => {
                updated += 1;
                let version = if *version == update.from { version.clone() } else { format!("{} → {version}", update.from) };
                let source =
                    source.as_deref().map_or("bundled".to_string(), |source| std::path::Path::new(source).strip_prefix(home).map_or(source.to_string(), |rest| format!("~/{}", rest.display())));
                (paint(styled, spinner::GREEN, "✓"), version, paint(styled, spinner::DIM, &source))
            }
            Ok(Outcome::Newest) => {
                newest += 1;
                (paint(styled, spinner::DIM, "·"), update.from.clone(), paint(styled, spinner::DIM, "up to date"))
            }
            Ok(Outcome::NoSource) => (paint(styled, spinner::DIM, "·"), update.from.clone(), paint(styled, spinner::DIM, plugins::NO_SOURCE)),
            Err(error) => {
                failed += 1;
                (paint(styled, spinner::RED, "✗"), update.from.clone(), paint(styled, spinner::RED, error))
            }
        };
        rows.push((mark, &update.name, version, note));
    }
    let name_width = rows.iter().map(|(_, name, ..)| name.chars().count()).max().unwrap_or(0);
    let version_width = rows.iter().map(|(_, _, version, _)| version.chars().count()).max().unwrap_or(0);
    let mut lines = Vec::new();
    for (mark, name, version, note) in rows {
        let name = format!("{}{}", paint(styled, spinner::BOLD, name), " ".repeat(name_width - name.chars().count()));
        lines.push(format!("{mark} {name}  {version:<version_width$}  {note}"));
    }
    if updates.len() == 1 {
        return lines;
    }
    let mut counts = vec![paint(styled, spinner::GREEN, &format!("{updated} updated"))];
    counts.push(paint(styled, spinner::DIM, &format!("{newest} up to date")));
    if failed > 0 {
        counts.push(paint(styled, spinner::RED, &format!("{failed} failed")));
    }
    lines.push(String::new());
    lines.push(counts.join(", "));
    lines
}

fn plugin_command(args: &[String]) -> Result<(), String> {
    let home = home()?;
    match args {
        [action, source] if action == "install" => println!("Installed {}.", plugins::install(&home, source)?),
        [action, names @ ..] if action == "update" => {
            for line in plugin_update_lines(&plugins::update(&home, names, &plugins::fetch_from_main)?, &home.to_string_lossy(), std::io::stdout().is_terminal()) {
                println!("{line}");
            }
        }
        [action, name] if action == "remove" => {
            plugins::remove(&home, name)?;
            println!("Removed {name}.");
        }
        [action] if action == "list" => {
            let disabled = settings::load(&home)?.disabled_plugins;
            for view in plugins::Plugins::new(&home).list() {
                let state = match (view.installed, disabled.contains(&view.name)) {
                    (false, _) => "available",
                    (true, true) => "disabled",
                    (true, false) => "enabled",
                };
                println!("{:<16} {:<10} {:<10} {}", view.name, view.version, state, view.description);
            }
        }
        _ => return Err(format!("Unknown plugin command.\n{}", help(std::io::stderr().is_terminal()))),
    }
    Ok(())
}

fn initialize_runtime() {
    // Windows sets no HOME outside Git Bash, and the tools and the bash they start read it.
    #[cfg(windows)]
    if std::env::var_os("HOME").is_none()
        && let Some(home) = std::env::home_dir()
    {
        // SAFETY: no other thread runs yet.
        unsafe { std::env::set_var("HOME", home) };
    }
    // ureq 3.6 defaults to aws-lc-rs; ring keeps the C build and 0.8 MB out of the binary. rustls 0.23.48 deprecates it for lacking post-quantum key exchange.
    #[allow(deprecated)]
    rustls::crypto::ring::default_provider().install_default().expect("no crypto provider is installed yet");
    process::exit_on_signal(clean_up_on_signal);
    // A previous process may have crashed with this pid. On /reload exec keeps our pid and the
    // handover file lives alongside the logs of the terminals the new server is about to adopt.
    #[cfg(unix)]
    if std::env::var_os(handover::ENV).is_none() {
        tools::remove_spills();
    }
    #[cfg(windows)]
    tools::remove_spills();
    #[cfg(windows)]
    tools::remove_dead_agents_spills();
    #[cfg(windows)]
    handover::wait_for_previous_server();
}

/// The whole program: what `agent` runs, and the agent ADE brings of its own (ade/agent).
pub fn main() {
    initialize_runtime();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match args.first().map(String::as_str) {
        Some("--mcp-gateway-stdio") if args.len() == 2 => Some(mcp::gateway::serve(&args[1])),
        Some("--mcp-oauth-stdio") if args.len() == 1 => Some(mcp::login_stdio()),
        Some("plugin") => Some(plugin_command(&args[1..])),
        Some("doctor") => Some(doctor_command(&args[1..])),
        Some("update") => Some(update_command(&args[1..])),
        Some("attach") => Some(serve::attach_command(&args[1..])),
        Some("service") => Some(service::command(&args[1..])),
        Some("hook") => Some(hook::command(&args[1..])),
        Some("status") => Some(status::command(&args[1..])),
        Some("message") => Some(message::command(&args[1..])),
        Some("crew") => Some(crew::command(&args[1..])),
        Some("--external-imports") if args.len() == 2 => Some(external_imports_command(&args[1])),
        Some("--login-stdio") if args.len() == 1 => Some(api::login::login_stdio()),
        Some("--account-usage") if args.len() == 1 => Some(account_usage_command()),
        Some("--workflow-evaluate") if args.len() == 1 => Some(agent::workflow::durable::command()),
        Some("eval-reviewer") => Some(eval_reviewer::command(&args[1..])),
        Some("connect") => Some(tailnet::connect_command(&args[1..])),
        Some("serve") if args.get(1).is_some_and(|arg| arg == "--tailnet") => Some(tailnet::serve_command(&args[2..])),
        _ => None,
    };
    if let Some(result) = command {
        if let Err(message) = result {
            eprintln!("error: {message}");
            std::process::exit(1);
        }
        return;
    }
    let options = match parse_args(args.clone()) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}\n{}", help(std::io::stderr().is_terminal()));
            std::process::exit(2);
        }
    };
    let result = if options.serve {
        home().and_then(|home| serve::redirect_output(&home)).and_then(|()| run_to_end(options))
    } else if options.login {
        let login = vec!["/login".to_string()];
        parse_args(login.clone()).and_then(|options| open_session(&options, &login))
    } else if options.acp && std::env::var_os(acp::SESSION_ENV).is_none() {
        acp::route(&args)
    } else if !(options.acp || options.headless || options.print || options.json) && std::io::stdout().is_terminal() {
        open_session(&options, &args)
    } else {
        run_to_end(options)
    };
    #[cfg(unix)]
    tools::shell_snapshot::cleanup();
    if let Err(message) = result {
        eprintln!("error: {message}");
        std::process::exit(1);
    }
}

/// `run`, then the token refresh its background model list may still be in.
fn run_to_end(options: Options) -> Result<(), String> {
    let result = run(options);
    api::accounts::finish_refresh(&home()?);
    result
}

fn parse_args(args: Vec<String>) -> Result<Options, String> {
    let acp = args.first().is_some_and(|command| command == "acp");
    let serve = args.first().is_some_and(|command| command == "serve");
    let mut options = Options { save: true, acp, serve, ..Options::default() };
    let mut words = Vec::new();
    let mut args = args.into_iter().skip(usize::from(acp || serve)).peekable();
    while let Some(arg) = args.next() {
        // `--model --print hi` must not set the model to `--print`.
        let mut value = |name: &str| args.next().filter(|value| !value.starts_with("--")).ok_or(format!("{name} needs a value."));
        if matches!(arg.as_str(), "--resume" | "-c" | "--continue") && options.resume.is_some() {
            return Err("Pass one of -c and --resume.".into());
        }
        match arg.as_str() {
            "--login" if acp => options.login = true,
            "--model" => options.model = Some(api::models::upgrade_pool_id(&value("--model")?)),
            "--tools" => options.tools = Some(value("--tools")?.split(',').map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect()),
            "--thinking" | "--effort" => {
                let level = value(&arg)?;
                if !settings::THINKING_LEVELS.contains(&level.as_str()) {
                    return Err(format!("{arg} takes one of: {}.", settings::THINKING_LEVELS.join(", ")));
                }
                options.thinking = Some(level);
            }
            "-r" | "--resume" => {
                if options.resume.is_some() {
                    return Err("Use only one of -c and -r.".into());
                }
                options.resume = Some(match args.next_if(|next| !next.starts_with('-')) {
                    Some(id) => Resume::Id(id),
                    None => Resume::Pick,
                });
            }
            "-c" | "--continue" => {
                if options.resume.is_some() {
                    return Err("Use only one of -c and -r.".into());
                }
                options.resume = Some(Resume::Latest);
            }
            "-p" | "--print" => options.print = true,
            "--json" => options.json = true,
            "--headless" => options.headless = true,
            "--parent" => options.parent = Some(value("--parent")?),
            "--add-dir" => options.add_dirs.push(value("--add-dir")?),
            "--missing-cwd" => options.missing_cwd = Some(value("--missing-cwd")?.into()),
            "--placed" => options.placed = Some(value("--placed")?),
            "--started-by" => options.started_by = Some(value("--started-by")?),
            "--delegated" => options.delegated = true,
            "--title" => options.title = Some(value("--title")?),
            "--on" => options.on = Some(value("--on")?),
            "--explore" => options.explore = true,
            "--web" => options.web = true,
            "--script" => options.script = true,
            "--trust" => options.trust = true,
            "--account" => {
                let account = value("--account")?;
                let (provider, name) = account.split_once('=').ok_or("--account needs provider=name.")?;
                options.account = Some((provider.into(), name.into()));
            }
            "--no-session" => options.save = false,
            "--auto" => options.permission_mode = Some(Mode::Auto),
            "--full-access" | "--yolo" => options.permission_mode = Some(Mode::FullAccess),
            "--ask" => options.permission_mode = Some(Mode::Ask),
            "--accept-edits" => options.permission_mode = Some(Mode::AcceptEdits),
            "-h" | "--help" => {
                println!("{}", help(std::io::stdout().is_terminal()));
                std::process::exit(0);
            }
            "--version" => {
                println!("agent {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--" => words.extend(args.by_ref()),
            flag if flag.starts_with('-') => return Err(format!("Unknown option {flag}.")),
            _ => words.push(arg),
        }
    }
    if !words.is_empty() {
        options.prompt = Some(words.join(" "));
    }
    if !options.save && options.resume.is_some() {
        return Err("--no-session cannot be combined with --resume or -c.".into());
    }
    if options.headless && options.print {
        return Err("--headless cannot be combined with --print.".into());
    }
    if options.script && !(options.headless && options.parent.is_some()) {
        return Err("--script needs --headless and --parent.".into());
    }
    if options.tools.is_some() && !(options.print || options.json || options.headless || options.acp) {
        return Err("--tools needs acp, -p, --json or --headless; /settings would reset the tool list.".into());
    }
    if options.serve && (options.print || options.json || options.headless || options.parent.is_some()) {
        return Err("serve runs an interactive session, so it takes no -p, --json, --headless or --parent.".into());
    }
    if options.on.is_some() && (options.print || options.json || options.headless || options.acp || options.parent.is_some()) {
        return Err("--on starts an interactive session, so it takes no acp, -p, --json, --headless or --parent.".into());
    }
    let picks_session = matches!(options.resume, Some(Resume::Pick));
    if options.acp && (options.print || options.json || options.headless || options.prompt.is_some() || options.resume.is_some()) {
        return Err("acp opens the editor's sessions, so it takes no message, -p, --json, --headless, -c or -r.".into());
    }
    if picks_session && (options.print || options.json || options.headless || options.parent.is_some()) {
        return Err("--resume without an id opens the session list, so it needs the interactive mode.".into());
    }
    if picks_session && options.prompt.is_some() {
        return Err("--resume without an id opens the session list and takes no message.".into());
    }
    Ok(options)
}

fn help(styled: bool) -> String {
    if styled { styled_help(USAGE) } else { USAGE.to_string() }
}

/// Styles USAGE by the shape of each line: headings end with ':', entries split name and text on two spaces.
fn styled_help(usage: &str) -> String {
    const BOLD: &str = "\x1b[1m";
    const DIM: &str = "\x1b[2m";
    const UNDERLINE: &str = "\x1b[4m";
    const RESET: &str = "\x1b[0m";
    let mut lines = Vec::new();
    for (index, line) in usage.lines().enumerate() {
        let styled = if index == 0 {
            let (name, version) = line.split_once(' ').unwrap_or((line, ""));
            format!("{BOLD}{name}{RESET} {DIM}{version}{RESET}")
        } else if line.is_empty() {
            String::new()
        } else if let Some(text) = line.strip_prefix("      ") {
            format!("      {DIM}{text}{RESET}")
        } else if let Some(entry) = line.strip_prefix("  ") {
            match entry.split_once("  ") {
                Some((name, rest)) => {
                    let text = rest.trim_start();
                    let gap = &entry[name.len()..entry.len() - text.len()];
                    format!("  {name}{gap}{DIM}{text}{RESET}")
                }
                None => line.to_string(),
            }
        } else if line.ends_with(':') {
            format!("{BOLD}{line}{RESET}")
        } else if let Some((label, rest)) = line.split_once(":  ") {
            let url = rest.trim_start();
            let gap = &line[label.len() + 1..line.len() - url.len()];
            format!("{BOLD}{label}:{RESET}{gap}{UNDERLINE}{url}{RESET}")
        } else {
            format!("{DIM}{line}{RESET}")
        };
        lines.push(styled);
    }
    lines.join("\n")
}

/// Interactive `agent`: shows the session in its environment, `--on` or `default_environment`.
fn open_session(options: &Options, args: &[String]) -> Result<(), String> {
    let piped = !std::io::stdin().is_terminal();
    // Piped stdin would become a message, which the session list has no place for.
    if matches!(options.resume, Some(Resume::Pick)) && piped {
        return Err("--resume without an id opens the session list, so it needs a terminal.".into());
    }
    let home = home()?;
    let settings = settings::load(&home)?;
    let mut environment = options.on.clone().unwrap_or_else(|| settings.default_environment.clone());
    tailnet::check(&settings, &environment)?;
    let cwd = std::env::current_dir().map_err(|e| format!("Cannot read the working directory: {e}"))?;
    let mut args = args.to_vec();
    if environment == tailnet::AUTO {
        // A piped message reaches only a session here.
        environment = if piped {
            tailnet::LOCAL.to_string()
        } else {
            let (chosen, why) = tailnet::place(&settings, &cwd);
            args.extend(["--placed".to_string(), why]);
            chosen
        };
    }
    if piped {
        if environment != tailnet::LOCAL {
            return Err(format!("A piped message cannot reach a session on {environment}; pass it as words after the flags."));
        }
        // Started before the screen, so "Reading the message from stdin..." stays visible.
        let stream = serve::Stream::Local(local_session(&home, options, &args, &cwd, piped, None)?);
        // crossterm on Windows reads keys from the console's `CONIN$`, whatever stdin is.
        #[cfg(unix)]
        read_keys_from_the_terminal()?;
        return serve::show(&home, &environment, || Ok(stream));
    }
    serve::show(&home, &environment, || {
        if environment == tailnet::LOCAL {
            return Ok(serve::Stream::Local(local_session(&home, options, &args, &cwd, false, None)?));
        }
        tailnet::start(&settings, &environment, &cwd, &args)
    })
}

/// Points stdin at the terminal on stdout once the session server holds the piped message. With stdin not a terminal
/// crossterm reads keys from `/dev/tty`, which kqueue on macOS cannot watch, so no key arrived.
#[cfg(unix)]
fn read_keys_from_the_terminal() -> Result<(), String> {
    use std::os::fd::AsRawFd;
    // SAFETY: ttyname returns null or a NUL-terminated name in a static buffer, copied out before any other call.
    let name = unsafe { libc::ttyname(libc::STDOUT_FILENO) };
    if name.is_null() {
        return Err(format!("Cannot find the terminal to read keys from: {}", std::io::Error::last_os_error()));
    }
    let path = unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy().into_owned();
    let terminal = std::fs::File::options().read(true).write(true).open(&path).map_err(|e| format!("Cannot open {path}: {e}"))?;
    // SAFETY: dup2 takes two descriptors this process owns; `terminal` stays open across the call.
    if unsafe { libc::dup2(terminal.as_raw_fd(), libc::STDIN_FILENO) } == -1 {
        return Err(format!("Cannot read keys from {path}: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

/// The running session `-r` or `-c` names in `cwd`, or a new session server for `args` there. `agent serve
/// --tailnet` calls it for the computers that start sessions on this one.
fn local_session(home: &std::path::Path, options: &Options, args: &[String], cwd: &std::path::Path, piped: bool, user_device: Option<&str>) -> Result<local_socket::Stream, String> {
    let resumed = match &options.resume {
        Some(Resume::Id(id)) => Some(id.clone()),
        Some(Resume::Latest) => Some(Session::latest(&home.join(".agents/sessions"), cwd)?),
        Some(Resume::Pick) | None => None,
    };
    if let Some(running) = resumed.map(|id| serve::find(home, &id)).transpose()?.flatten()
        && let Some(stream) = serve::try_connect(home, running.pid)?
    {
        if options.prompt.is_some() || piped {
            return Err(format!("Session {} is running in another terminal; attach to it with `agent attach {}` and send the message there.", running.session, running.session));
        }
        return Ok(stream);
    }
    if piped && std::io::stderr().is_terminal() {
        // An inherited pipe that never closes (IDE task, ssh) would otherwise hang here silently.
        eprintln!("Reading the message from stdin...");
    }
    serve::start(home, args, cwd, piped, user_device)
}

fn run(options: Options) -> Result<(), String> {
    // Piped stdin would become a message, and without a terminal on stdout print mode runs instead of the TUI.
    if !options.serve && matches!(options.resume, Some(Resume::Pick)) && !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        return Err("--resume without an id opens the session list, so it needs a terminal.".into());
    }
    if !options.serve && options.on.is_some() {
        return Err("--on starts an interactive session, so it needs a terminal.".into());
    }
    let home = home()?;
    // The flags below apply to this run only; /settings saves only the keys it changes.
    let cwd = std::env::current_dir().map_err(|e| format!("Cannot read the working directory: {e}"))?;
    let mut settings = settings::load_in(&home, &cwd, options.trust)?;
    settings.reset_to_defaults();
    let model_flag = options.model.clone();
    if let Some(model) = options.model {
        settings.model = model;
    }
    let thinking_flag = options.thinking.is_some();
    if let Some(thinking) = options.thinking {
        settings.thinking = thinking;
    }
    if let Some(mode) = options.permission_mode {
        settings.permission_mode = mode;
    }
    let trust_for_run = (options.trust && !settings.trusts(&cwd)).then(|| prompt::trust_root(&cwd));
    if let Some(root) = &trust_for_run {
        settings.trusted_projects.push(root.display().to_string());
    }
    // Joined by part: the model and the user read paths under it, and Windows keeps a `/` as it was given.
    let sessions_dir = home.join(".agents").join("sessions");
    let (session, mut saved) = match &options.resume {
        Some(Resume::Id(id)) => Session::resume(&sessions_dir, id)?,
        Some(Resume::Latest) => Session::resume(&sessions_dir, &Session::latest(&sessions_dir, &cwd)?)?,
        Some(Resume::Pick) | None => (Session::start(&sessions_dir, options.save, &cwd, &settings.model)?, Saved::default()),
    };
    let journal = std::mem::take(&mut saved.journal);
    // Per-session choices never change settings.json. A copied, imported or old session must not grant
    // permission the current host did not grant. Explicit command-line choices always take precedence.
    let mut resume = tui::ResumeOptions::default();
    if options.serve
        && let Some(config) = &saved.config
    {
        if model_flag.is_none() {
            resume.model = Some(config.model.clone());
        }
        if !thinking_flag {
            resume.effort = Some(config.effort.clone());
        }
        let rank = |mode: Mode| agent::permissions::MODES.iter().position(|m| *m == mode);
        if options.permission_mode.is_none() && rank(config.mode) < rank(settings.permission_mode) {
            settings.permission_mode = config.mode;
        }
    }
    if let Some(path) = session.path.as_deref().filter(|_| options.resume.is_some()) {
        let transfer = move_thread::state(path)?;
        let readonly = transfer["moved"].is_object() || transfer["pending"].is_object();
        if readonly || transfer["maxMode"].is_string() {
            if !options.serve || options.parent.is_some() || !options.add_dirs.is_empty() || readonly && options.prompt.is_some() {
                return Err(format!("This transferred thread cannot run with these options. Open it with agent --resume {} or in the window to review its status.", session.id));
            }
            if readonly {
                saved.goal = None;
            }
            if let Some(limit) = transfer["maxMode"].as_str() {
                let rank = |mode: Mode| agent::permissions::MODES.iter().position(|m| *m == mode);
                let ceiling = Mode::parse(limit).unwrap_or(Mode::Ask);
                if rank(settings.permission_mode) > rank(ceiling) {
                    settings.permission_mode = ceiling;
                }
                if limit == "plan" && saved.plan == tools::plan::Plan::Off {
                    saved.plan = tools::plan::Plan::Drafting;
                }
            }
        }
    }
    let client = Client::new(&home)?;
    settings.default_accounts.extend(client.account_names(&saved.accounts));
    if let Some((provider, name)) = options.account {
        settings.default_accounts.insert(provider, name);
    }
    client.configure(&settings);
    // A run starts on the cached catalog when it lists the model: the lists take 1-3 s of network.
    let cached_catalog = client.load_cached_catalog(resume.model.as_ref().unwrap_or(&settings.model));
    // A session moves to these lists when they arrive; a one-shot run on the cached catalog only refreshes the cache.
    let model_lists = std::thread::spawn({
        let client = client.clone();
        move || client.fetch_catalog()
    });
    // Downloads only a missing file; the refresh of cached ones runs behind it, so startup never waits on it.
    let modes_error = modes::fetch(&home, &settings.ponytail, &settings.caveman, false).err();
    #[cfg(unix)]
    tools::shell_snapshot::start(settings.shell_snapshot, session.path.as_deref());
    let startup_errors: Vec<_> = modes_error.into_iter().collect();
    // Subagents use the copy their parent refreshed seconds earlier.
    if options.parent.is_none() {
        std::thread::spawn({
            let (home, ponytail, caveman) = (home.clone(), settings.ponytail.clone(), settings.caveman.clone());
            move || modes::fetch(&home, &ponytail, &caveman, true)
        });
        std::thread::spawn({
            let home = home.clone();
            move || snapshots::prune(&home)
        });
    }
    if let Some(max_age) = settings.prune_sessions_after() {
        Session::prune(&sessions_dir, max_age);
    }
    if let Some(parent) = options.parent.as_ref().filter(|_| options.resume.is_none()) {
        session.append(&serde_json::json!({"type": "parent", "session": parent}))?;
    }
    // Before agent.plugins.sync starts the processes, so they run the updated code.
    let plugin_updates = plugins::update_bundled(&home);
    let mut agent = Agent::new(client, &settings, home.clone(), cwd, session, sessions_dir, options.parent.clone());
    agent.plugins.sync(&settings.disabled_plugins, &settings.plugin_settings);
    agent.mcp.sync(&settings.disabled_mcp, &settings.approved_mcp);
    if let Ok(list) = std::env::var(mcp::CLIENT_SERVERS_ENV) {
        let list = serde_json::from_str(&list).map_err(|e| format!("{}: {e}", mcp::CLIENT_SERVERS_ENV))?;
        agent.mcp.set_client_servers(&list, &settings.disabled_mcp, &settings.approved_mcp)?;
    }
    agent.load(saved);
    for dir in &options.add_dirs {
        agent.add_dir(dir)?;
    }
    let mut prompt = options.prompt;
    if options.headless && options.parent.is_some() {
        prompt = Some(read_subagent_stdin(agent.steering.clone())?);
    // In acp mode stdin carries the protocol.
    } else if !options.acp && !std::io::stdin().is_terminal() {
        let mut piped = String::new();
        // An inherited pipe that never closes (IDE task, ssh) would otherwise hang here silently.
        if !options.serve && std::io::stderr().is_terminal() {
            eprintln!("Reading the message from stdin...");
        }
        std::io::stdin().read_to_string(&mut piped).map_err(|e| format!("Cannot read stdin: {e}"))?;
        if !piped.trim().is_empty() {
            prompt = Some(match prompt {
                Some(words) => format!("{words}\n\n{}", piped.trim_end()),
                None => piped.trim_end().to_string(),
            });
        }
    }
    if !options.serve {
        for error in &startup_errors {
            eprintln!("{error}");
        }
        #[cfg(unix)]
        tools::shell_snapshot::on_error(|error| eprintln!("{error}"));
        // acp waits at its first prompt instead, so session/new answers while the servers connect.
        if !options.acp {
            // limit_tools refuses a tool that is not there yet, and a background script calls its tools at once.
            let names_mcp_tool = options.tools.iter().flatten().chain(&prompt).any(|text| text.contains("mcp__"));
            let limit = if names_mcp_tool { mcp::CONNECT_TIMEOUT } else { acp::MCP_WAIT };
            agent.mcp.settled(limit);
            for notice in acp::mcp_notices(&agent, limit) {
                eprintln!("{notice}");
            }
        }
        if let Some(error) = agent.mcp.list().1 {
            eprintln!("{error}");
        }
        if let Some(notice) = agent.session.fork_notice(&agent.home) {
            eprintln!("{notice}");
        }
        for notice in &plugin_updates {
            eprintln!("{notice}");
        }
        if !cached_catalog {
            for notice in agent.client.adopt(model_lists.join().expect("the model lists thread")) {
                eprintln!("{notice}");
            }
        }
        match agent.settle_model(&mut settings) {
            // A run that asked for a model by flag has no one watching stderr; swapping it would quietly answer for another model.
            Ok(Some(_)) if model_flag.is_some() && !options.acp => return Err(format!("--model {}: no account lists this model.", model_flag.unwrap_or_default())),
            Ok(Some(notice)) => eprintln!("{notice}"),
            Ok(None) => {}
            // An editor asks for a login when session/new finds no model to run, which it cannot show if this exits.
            Err(error) if options.acp => eprintln!("{error}"),
            Err(error) => return Err(error),
        }
        agent.announce_session();
        // After settle_model, which resets the tools. Only the root spawns, runs terminals and searches the web, and a child has no UI to ask in.
        if options.parent.is_some() {
            let web = |name: &str| options.web && matches!(name, "WebSearch" | "WebFetch" | "GetSearchContent");
            let root_only = |name: &str| tools::facts(name).is_some_and(|facts| facts.root_only);
            let keep = |name: &str| if options.explore { matches!(name, "Read" | "Grep" | "Glob" | "LSP") } else { !root_only(name) || web(name) };
            if let Some(tools) = agent.tools.as_array_mut() {
                tools.retain(|tool| keep(tool["name"].as_str().unwrap_or_default()));
                // Only the root starts background work: a terminal, or a script, which runs in a child of its own.
                for tool in tools.iter_mut().filter(|tool| tool["name"] == "Bash" || tool["name"] == "Code") {
                    if let Some(properties) = tool["input_schema"]["properties"].as_object_mut() {
                        properties.remove("run_in_background");
                    }
                }
            }
            // An explore child only reads and reports, so the ponytail and caveman style rules would be dead weight.
            if options.explore {
                agent.modes.clear();
            }
        }
        if let Some(allowed) = &options.tools {
            agent.limit_tools(allowed)?;
        }
        let result = if options.acp {
            acp::serve(&mut agent)
        } else if options.headless {
            headless_mode(&mut agent, prompt.as_deref().unwrap_or_default(), options.script)
        } else {
            print_mode(&mut agent, &prompt.ok_or("A message is needed with --print, --json or a piped stdout.")?, options.json)
        };
        agent.terminals.lock().unwrap().kill_all();
        agent.subagents.lock().unwrap().stop_all();
        tools::remove_spills();
        return result;
    }
    agent.interactive = true;
    agent.asks = true;
    // Its card is how `agent attach` finds this session, so a session server without one would be unreachable.
    agent.inbox = Some(agent::peers::open(&home, &agent.follow_ups, &agent.stopping).map_err(|error| format!("Cannot list this session for agent attach: {error}"))?);
    agent.started_by = options.started_by;
    agent.delegated = options.delegated;
    if let Err(error) = handover::adopt(&mut agent, &settings) {
        eprintln!("{error}");
    }
    if let Some(title) = options.title {
        agent.session.rename(&title)?;
        agent.title = title;
    }
    agent.describe_to_peers(false);
    agent.snapshots = snapshots::Snapshots::open(&home, &agent.cwd);
    let socket = serve::socket(&home, std::process::id());
    let result = tui::run(
        agent,
        tui::Setup {
            home: home.clone(),
            settings,
            trust_for_run,
            thinking_flag,
            prompt,
            pick_session: matches!(options.resume, Some(Resume::Pick)),
            startup_errors,
            plugin_updates,
            missing_cwd: options.missing_cwd,
            placed: options.placed,
            journal,
        },
        model_lists,
        resume,
        &socket,
    );
    match result {
        #[cfg(unix)]
        Ok(Some(reload)) => reload_server(reload),
        #[cfg(windows)]
        Ok(Some(reload)) => reload_server(&home, reload),
        Ok(_) => {
            serve::remove_log(&home);
            Ok(())
        }
        Err(error) => Err(error),
    }
}

/// /reload: the same pid becomes the binary on disk, so its socket path, cross-session card and log stay, and exec
/// closes the session file's lock with every other descriptor before the new server takes it. `handover::prepare`
/// already ended the children the new server does not take over.
#[cfg(unix)]
fn reload_server(mut command: std::process::Command) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    tools::shell_snapshot::cleanup();
    api::accounts::finish_refresh(&home()?);
    Err(format!("Cannot restart the session server: {}", command.exec()))
}

/// /reload on Windows, which has no exec: the new server gets a pid of its own and waits for this one to exit, which
/// closes the session file and, through this process's job, its children. Terminals find it through `serve::hand_over_to`.
#[cfg(windows)]
fn reload_server(home: &std::path::Path, mut command: std::process::Command) -> Result<(), String> {
    command.env(handover::PREVIOUS_ENV, std::process::id().to_string()).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let server = process::spawn_detached(&mut command).map_err(|e| format!("Cannot restart the session server: {e}"))?;
    serve::hand_over_to(home, server.id())?;
    serve::remove_log(home);
    Ok(())
}

/// The panic hook's terminal restore does not run when a signal ends the process, so a `kill` would leave the shell in raw mode.
fn clean_up_on_signal() {
    tools::remove_spills();
    let _ = std::fs::remove_dir_all(tools::web::store_dir());
    if let Ok(home) = home() {
        serve::remove_files(&home);
    }
    if std::io::stdout().is_terminal() {
        tui::leave(&mut std::io::stdout());
    }
    if let Ok(home) = home() {
        api::accounts::finish_refresh(&home);
    }
}

const PRINT_BACKGROUND_CEILING: std::time::Duration = std::time::Duration::from_secs(600);

/// Non-interactive run: streams text to stdout (or nothing with --json) and progress to stderr.
fn print_mode(agent: &mut Agent, prompt: &str, json: bool) -> Result<(), String> {
    report_skipped_imports(agent);
    agent.text_to_stdout = !json;
    let mut on_event = |event| match event {
        Event::Text(text) if !json => {
            print!("{}", terminal_safe(&text));
            let _ = std::io::stdout().flush();
        }
        Event::ToolStart { name, input, .. } if !json => eprintln!("· {} {}", terminal_safe(&name), terminal_safe(&preview(&input))),
        Event::Notice(text) => eprintln!("{}", terminal_safe(&text)),
        Event::EditHook { label, failure: None } => eprintln!("[edit-hooks] {}", terminal_safe(&label)),
        Event::EditHook { label, failure: Some(output) } => eprintln!("{}", terminal_safe(&agent::edit_hooks::failure(&label, &output))),
        Event::SubagentDone(run) => eprintln!("{}", terminal_safe(&run.summary())),
        Event::Permission { request, reply, .. } => {
            eprintln!("Denied {}: {} (print mode cannot ask; use --auto or --full-access)", request.kind.label(), terminal_safe(&request.brief()));
            let _ = reply.send(Decision::Deny);
        }
        Event::Reviewed { allowed, reason, .. } => eprintln!("auto {}: {}", if allowed { "allowed" } else { "denied" }, terminal_safe(&reason)),
        Event::TurnEnd { .. } if !json => println!(),
        _ => {}
    };
    let mut answer = agent.prompt(prompt, &mut on_event);
    // Background subagents and workflows report back as follow-ups; each handled one restarts the idle ceiling.
    let mut idle_since = std::time::Instant::now();
    while answer.is_ok() && agent.has_background_work() && idle_since.elapsed() < PRINT_BACKGROUND_CEILING {
        std::thread::sleep(std::time::Duration::from_millis(200));
        if agent.follow_ups.lock().unwrap().is_empty() {
            continue;
        }
        match agent.run_follow_ups(&mut on_event) {
            Ok(text) if text.is_empty() => {}
            result => answer = result,
        }
        idle_since = std::time::Instant::now();
    }
    if json {
        // A script reading stdout gets a JSON line on failure too, not an empty string.
        match &answer {
            Ok(answer) => println!("{}", agent.summary(answer)),
            Err(message) => println!("{}", serde_json::json!({"error": message})),
        }
    }
    answer.map(|_| ())
}

fn report_skipped_imports(agent: &Agent) {
    for notice in agent.instructions.lock().unwrap().sources.iter().filter_map(agent::prompt::Source::skipped_notice) {
        eprintln!("{}", terminal_safe(&notice));
    }
}

/// Child-process mode: one JSON object per line on stdout, which the parent's subagent tool reads.
/// `script`: `prompt` is a Code script to run, not a message for the model.
fn headless_mode(agent: &mut Agent, prompt: &str, script: bool) -> Result<(), String> {
    report_skipped_imports(agent);
    let line = |event: Value| {
        println!("{event}");
        let _ = std::io::stdout().flush();
    };
    if prompt.trim().is_empty() {
        let message = "Headless mode needs a message.";
        line(serde_json::json!({"type": "error", "message": message}));
        return Err(message.into());
    }
    // A script's session holds no conversation to view or resume, so its parent shows the script instead.
    if let Some(path) = agent.session.path.as_ref().filter(|_| !script) {
        line(serde_json::json!({"type": "session", "path": path}));
    }
    let mut on_event = |event| match event {
        Event::Notice(text) if text.starts_with("Skipped external import ") => eprintln!("{}", terminal_safe(&text)),
        Event::ToolStart { name, .. } => line(serde_json::json!({"type": "tool", "name": name})),
        Event::ToolProgress { id, text } => line(serde_json::json!({"type": "progress", "id": id, "text": text})),
        Event::Outbox { to, text } => line(serde_json::json!({"type": "message", "to": to, "text": text})),
        Event::Permission { reply, .. } => _ = reply.send(Decision::Redirect(agent::permissions::NO_ONE_TO_ASK.into())),
        _ => {}
    };
    let result = if script { agent.background_script(prompt, &mut on_event) } else { agent.prompt(prompt, &mut on_event) };
    line(usage::entry(&agent.model, agent.usage, process::now_ms()));
    match &result {
        Ok(answer) => line(serde_json::json!({"type": "done", "answer": answer})),
        Err(message) => line(serde_json::json!({"type": "error", "message": message})),
    }
    result.map(|_| ())
}

/// A subagent's stdin, one JSON string per line: its task, then messages the user sends while it runs, which steer it.
fn read_subagent_stdin(steering: agent::Steering) -> Result<String, String> {
    let mut lines = BufReader::new(std::io::stdin()).lines();
    let task = lines.next().ok_or("No task on stdin.")?.map_err(|e| format!("Cannot read stdin: {e}"))?;
    let task = serde_json::from_str(&task).map_err(|e| format!("The task is not a JSON string: {e}"))?;
    std::thread::spawn(move || {
        for line in lines.map_while(Result::ok) {
            if let Ok(text) = serde_json::from_str(&line) {
                steering.lock().unwrap().push((text, Vec::new(), None));
            }
        }
    });
    Ok(task)
}

fn preview(input: &Value) -> String {
    let text = input.to_string();
    match text.char_indices().nth(160) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    }
}

/// Model and tool text can carry escape sequences (OSC 52 writes the clipboard); the TUI drops them in `to_ansi`.
fn terminal_safe(text: &str) -> String {
    text.chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn account_flag_names_a_provider_and_an_account() {
        let options = super::parse_args(vec!["--account".into(), "anthropic=work".into()]).unwrap();
        assert_eq!(options.account, Some(("anthropic".into(), "work".into())));
        assert!(super::parse_args(vec!["--account".into(), "work".into()]).is_err());
    }

    #[test]
    fn tools_flag_lists_names_and_needs_a_run_without_the_ui() {
        let args = |list: &[&str]| list.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        let options = super::parse_args(args(&["--tools", "Read, Grep,", "-p", "hi"])).unwrap();
        assert_eq!(options.tools, Some(vec!["Read".to_string(), "Grep".to_string()]));
        assert!(super::parse_args(args(&["--tools", "Read", "hi"])).is_err());
    }

    #[test]
    fn acp_command_takes_flags_but_no_message() {
        let args = |list: &[&str]| list.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        let options = super::parse_args(args(&["acp", "--auto", "--tools", "Read"])).unwrap();
        assert!(options.acp && options.prompt.is_none());
        assert!(super::parse_args(args(&["acp", "hi"])).is_err());
        assert!(super::parse_args(args(&["acp", "-p"])).is_err());
        // The editor opens sessions itself, and every session's process gets these flags.
        assert!(super::parse_args(args(&["acp", "-c"])).is_err());
        assert!(super::parse_args(args(&["acp", "-r", "abc123"])).is_err());
        assert!(!super::parse_args(args(&["-p", "acp"])).unwrap().acp);
        assert!(super::parse_args(args(&["acp", "--login"])).unwrap().login);
        assert!(super::parse_args(args(&["--login"])).is_err());
    }

    #[test]
    fn on_names_an_environment_for_interactive_sessions_only() {
        let args = |list: &[&str]| list.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        let options = super::parse_args(args(&["--on", "studio", "fix", "it"])).unwrap();
        assert_eq!((options.on.as_deref(), options.prompt.as_deref()), (Some("studio"), Some("fix it")));
        assert!(super::parse_args(args(&["serve", "--on", "studio"])).unwrap().serve);
        assert!(super::parse_args(args(&["--on", "studio", "-p", "hi"])).is_err());
        assert!(super::parse_args(args(&["--on"])).is_err());
    }

    #[test]
    fn a_managed_session_takes_its_orchestrator_its_title_and_a_prompt_that_may_start_with_a_dash() {
        let args = ["serve", "--started-by", "studio:abc", "--title", "api pagination", "--", "--help", "is", "broken"].map(String::from).to_vec();
        let options = super::parse_args(args).unwrap();
        assert_eq!((options.started_by.as_deref(), options.title.as_deref(), options.prompt.as_deref()), (Some("studio:abc"), Some("api pagination"), Some("--help is broken")));
    }

    #[test]
    fn thinking_flag_takes_only_known_levels() {
        assert_eq!(super::parse_args(vec!["--effort".into(), "low".into()]).unwrap().thinking.as_deref(), Some("low"));
        assert!(super::parse_args(vec!["--effort".into(), "huge".into()]).is_err());
        assert_eq!(super::parse_args(vec!["--thinking".into(), "low".into()]).unwrap().thinking.as_deref(), Some("low"));
        assert!(super::parse_args(vec!["--thinking".into(), "huge".into()]).is_err());
    }

    #[test]
    fn no_session_refuses_to_reopen_a_saved_session() {
        assert!(super::parse_args(vec!["--no-session".into(), "-c".into()]).is_err());
        assert!(super::parse_args(vec!["--resume".into(), "abc".into(), "--no-session".into()]).is_err());
        assert!(super::parse_args(vec!["--no-session".into()]).is_ok());
    }

    #[test]
    fn conflicting_or_missing_flag_values_are_refused() {
        assert!(super::parse_args(vec!["-c".into(), "--resume".into(), "abc".into()]).is_err());
        assert!(super::parse_args(vec!["--model".into(), "--print".into(), "hi".into()]).is_err());
        assert!(super::parse_args(vec!["--headless".into(), "--print".into(), "hi".into()]).is_err());
        assert!(super::parse_args(vec!["--headless".into(), "--script".into()]).is_err());
        assert!(super::parse_args(vec!["--headless".into(), "--parent".into(), "ab12".into(), "--script".into()]).is_ok());
    }

    #[test]
    fn resume_flag_without_an_id_picks_a_session_only_in_the_interactive_mode() {
        let parse = |args: &[&str]| super::parse_args(args.iter().map(|arg| arg.to_string()).collect());
        assert!(matches!(parse(&["-r", "ab12"]).unwrap().resume, Some(super::Resume::Id(id)) if id == "ab12"));
        assert!(matches!(parse(&["-r"]).unwrap().resume, Some(super::Resume::Pick)));
        assert!(matches!(parse(&["--resume", "--auto"]).unwrap().resume, Some(super::Resume::Pick)));
        for refused in [&["-r", "-p"][..], &["--headless", "-r"], &["-r", "--parent", "ab12"], &["hi", "-r"], &["-r", "--", "hi"], &["-c", "-r"], &["-r", "ab12", "-c"]] {
            assert!(parse(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn terminal_safe_drops_escape_sequences() {
        assert_eq!(super::terminal_safe("a\x1b]52;c;eA==\x07b\n\tc\u{9b}"), "a]52;c;eA==b\n\tc");
    }

    #[test]
    fn plugin_update_lines_align_each_outcome_and_count_them() {
        use super::plugin_update_lines;
        use super::plugins::{Outcome, Update};
        let update = |name: &str, from: &str, outcome| Update { name: name.into(), from: from.into(), outcome };
        let updates = [
            update("usagefleet", "1.2.0", Ok(Outcome::Copied { version: "1.3.0".into(), source: None })),
            update("mine", "0.3.1", Ok(Outcome::Copied { version: "0.3.1".into(), source: Some("/home/a/code/mine".into()) })),
            update("notes", "2.0.0", Ok(Outcome::Newest)),
            update("gone", "1.0.0", Err("Cannot read /x: missing".into())),
        ];
        assert_eq!(
            plugin_update_lines(&updates, "/home/a", false),
            [
                "✓ usagefleet  1.2.0 → 1.3.0  bundled",
                "✓ mine        0.3.1          ~/code/mine",
                "· notes       2.0.0          up to date",
                "✗ gone        1.0.0          Cannot read /x: missing",
                "",
                "2 updated, 1 up to date, 1 failed",
            ]
        );
        assert_eq!(plugin_update_lines(&updates[2..3], "/home/a", false), ["· notes  2.0.0  up to date"]);
        assert_eq!(plugin_update_lines(&[], "/home/a", false), ["No plugins installed."]);
    }

    #[test]
    fn help_dims_descriptions_and_bolds_headings() {
        let styled = super::styled_help("agent v1\nFast.\n\nFlags:\n  --ask  Ask first\n  agent -c\n      Continue\nDocs:  https://x.dev");
        let lines: Vec<&str> = styled.lines().collect();
        assert_eq!(lines[0], "\x1b[1magent\x1b[0m \x1b[2mv1\x1b[0m");
        assert_eq!(lines[1], "\x1b[2mFast.\x1b[0m");
        assert_eq!(lines[3], "\x1b[1mFlags:\x1b[0m");
        assert_eq!(lines[4], "  --ask  \x1b[2mAsk first\x1b[0m");
        assert_eq!(lines[5], "  agent -c");
        assert_eq!(lines[6], "      \x1b[2mContinue\x1b[0m");
        assert_eq!(lines[7], "\x1b[1mDocs:\x1b[0m  \x1b[4mhttps://x.dev\x1b[0m");
    }
}
