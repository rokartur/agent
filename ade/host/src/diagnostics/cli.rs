//! The commands the app answers in a terminal without opening its window: `triage`, `trace summary` and
//! `feedback list`, as T3 Code's `t3` has them. The word is the first argument and nothing else, so a folder of that
//! name opens as `./triage`. Each command reads the files the window reads, from the same store root, before the
//! window opens and without opening the store.
//!
//! Exit codes: 0 done, 1 the command failed, 2 the arguments are wrong.

use std::io::{BufRead, IsTerminal as _, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use super::env::{Env, Layers};
use super::feedback::{self, FeedbackMode};
use super::{process, time, trace, triage};

pub const TRIAGE: &str = "triage";
pub const TRACE: &str = "trace";
pub const FEEDBACK: &str = "feedback";
/// The first arguments this module answers.
pub const WORDS: [&str; 3] = [TRIAGE, TRACE, FEEDBACK];
const DEFAULT_LIMIT: usize = 25;
const FAILED: i32 = 1;
const USAGE: i32 = 2;

/// An agent CLI `triage` can hand the terminal to.
#[derive(Debug, PartialEq)]
struct AgentCli {
    id: &'static str,
    command: &'static str,
    label: &'static str,
    /// What goes before the prompt to keep the session open after it.
    prompt_args: &'static [&'static str],
    /// The variable that moves its state folder, and the folder's name in the home directory.
    state: Option<(&'static str, &'static str)>,
}

static AGENTS: [AgentCli; 4] = [
    AgentCli { id: "agent", command: "agent", label: "Agent", prompt_args: &[], state: None },
    AgentCli { id: "claude", command: "claude", label: "Claude Code", prompt_args: &[], state: Some(("CLAUDE_CONFIG_DIR", ".claude")) },
    AgentCli { id: "codex", command: "codex", label: "Codex", prompt_args: &[], state: Some(("CODEX_HOME", ".codex")) },
    AgentCli { id: "antigravity", command: "agy", label: "Antigravity", prompt_args: &["--prompt-interactive"], state: Some(("GEMINI_HOME", ".gemini")) },
];

/// What the commands take from the system besides the store's files. A test gives its own.
pub struct Host {
    pub now_ms: u64,
    pub policy: PathBuf,
    /// This program's path, empty when the system does not say.
    pub exe: String,
    pub os: String,
    /// Whether the app runs, in words.
    pub app: String,
    /// Stdin and stdout are a terminal, so a question can be asked.
    pub interactive: bool,
    /// Runs right before an agent takes the terminal.
    pub before_agent: fn(),
}

pub struct Io<'a> {
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
    pub input: &'a mut dyn BufRead,
}

#[derive(Debug, PartialEq)]
enum Parsed {
    Help(String),
    Triage { agent: Option<&'static AgentCli>, model: Option<String> },
    TraceSummary { since: Option<Duration>, limit: usize },
    FeedbackList { json: bool },
}

/// Runs the command `args` name and returns its exit code; None when they name none, and the window opens.
pub fn run(args: &[String]) -> Option<i32> {
    let word = args.get(1).map(String::as_str).filter(|word| WORDS.contains(word))?;
    let Some(home) = std::env::home_dir() else {
        eprintln!("Agent cannot find your home directory, so it cannot find its files. Nothing was read or written.");
        return Some(FAILED);
    };
    let env = Env::from_process(&home.join(".agents").join("app"));
    let exe = std::env::current_exe().map(|exe| exe.display().to_string()).unwrap_or_default();
    // Only triage describes the machine; the other commands start no program.
    let (os, app) = if word == TRIAGE { (triage::os_description(), triage::app_process(&(process::Probe::system().table)(), &exe, env.pid)) } else { Default::default() };
    let host = Host {
        now_ms: time::now_ms(),
        policy: ade_core::policy::file(),
        exe,
        os,
        app,
        interactive: std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
        before_agent: leave_interrupt_to_the_agent,
    };
    let (stdin, mut stdout, mut stderr) = (std::io::stdin(), std::io::stdout(), std::io::stderr());
    let mut input = stdin.lock();
    Some(execute(&args[1..], &env, &host, &mut Io { out: &mut stdout, err: &mut stderr, input: &mut input }))
}

/// `args` start at the command's word.
pub fn execute(args: &[String], env: &Env, host: &Host, io: &mut Io) -> i32 {
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            let _ = writeln!(io.err, "{error}");
            return USAGE;
        }
    };
    let done = match parsed {
        Parsed::Help(usage) => writeln!(io.out, "{usage}").map(|()| 0).map_err(|error| error.to_string()),
        Parsed::Triage { agent, model } => run_triage(args, env, host, io, agent, model.as_deref()),
        Parsed::TraceSummary { since, limit } => trace::summary(&trace::trace_path(&env.root), since, limit, host.now_ms).map(|text| {
            let _ = write!(io.out, "{text}");
            0
        }),
        Parsed::FeedbackList { json } => list_feedback(env, host, io, json),
    };
    done.unwrap_or_else(|error| {
        let _ = writeln!(io.err, "{error}");
        FAILED
    })
}

fn usage(command: &str) -> String {
    match command {
        TRIAGE => format!(
            "Usage: Agent triage [--agent {}] [--model <id>]\n\nInvestigate an Agent problem on this machine with a coding agent, and help file a good issue.\n\n  --agent <name>  Agent CLI to use. Default: ask when several are installed.\n  --model <id>    Model passed through to the agent CLI. Default: the agent's default.",
            AGENTS.iter().map(|agent| agent.id).collect::<Vec<_>>().join("|")
        ),
        TRACE => format!(
            "Usage: Agent trace summary [--since 30m] [--limit {DEFAULT_LIMIT}]\n\nSummarize the app's trace file: counts, rates and durations by span name.\n\n  --since <time>  Only count spans that ended in this window, for example 30m or 2h.\n  --limit <n>     Number of span names to show, busiest first. Default: {DEFAULT_LIMIT}."
        ),
        _ => "Usage: Agent feedback list [--json]\n\nList recent feedback reports saved on this machine, newest first. Nothing is sent.\n\n  --json  Print the reports as JSON.".to_string(),
    }
}

/// The options after the command's words: a bare `--name`, and `--name value` or `--name=value` for one with a value.
fn options<'a>(rest: &[&'a str], command: &str, valued: &[&str], bare: &[&str]) -> Result<Vec<(&'a str, &'a str)>, String> {
    let mut found = Vec::new();
    let mut rest = rest.iter().copied();
    while let Some(arg) = rest.next() {
        let (name, inline) = arg.split_once('=').map_or((arg, None), |(name, value)| (name, Some(value)));
        if bare.contains(&name) && inline.is_none() {
            found.push((name, ""));
        } else if valued.contains(&name) {
            let value = inline.or_else(|| rest.next()).filter(|value| !value.is_empty()).ok_or_else(|| format!("`{name}` needs a value.\n\n{}", usage(command)))?;
            found.push((name, value));
        } else {
            return Err(format!("`{arg}` is not an option of this command.\n\n{}", usage(command)));
        }
    }
    Ok(found)
}

fn parse(args: &[String]) -> Result<Parsed, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let command = words.first().copied().unwrap_or_default();
    if words.iter().any(|word| matches!(*word, "-h" | "--help")) {
        return Ok(Parsed::Help(usage(command)));
    }
    match words.as_slice() {
        [TRIAGE, rest @ ..] => {
            let (mut agent, mut model) = (None, None);
            for (name, value) in options(rest, command, &["--agent", "--model"], &[])? {
                if name == "--agent" {
                    agent = Some(AGENTS.iter().find(|agent| agent.id == value).ok_or_else(|| format!("`{value}` is not an agent CLI triage starts.\n\n{}", usage(command)))?);
                } else {
                    model = Some(value.to_string());
                }
            }
            Ok(Parsed::Triage { agent, model })
        }
        [TRACE, "summary", rest @ ..] => {
            let (mut since, mut limit) = (None, DEFAULT_LIMIT);
            for (name, value) in options(rest, command, &["--since", "--limit"], &[])? {
                if name == "--since" {
                    since = Some(time::parse_duration(value).ok_or_else(|| format!("`--since` takes a time such as 30m or 2h, not `{value}`.\n\n{}", usage(command)))?);
                } else {
                    limit = value.parse().ok().filter(|limit| *limit > 0).ok_or_else(|| format!("`--limit` takes a whole number above zero, not `{value}`.\n\n{}", usage(command)))?;
                }
            }
            Ok(Parsed::TraceSummary { since, limit })
        }
        [FEEDBACK, "list", rest @ ..] => Ok(Parsed::FeedbackList { json: !options(rest, command, &[], &["--json"])?.is_empty() }),
        [TRACE, ..] => Err(format!("`trace` has one command: `summary`.\n\n{}", usage(command))),
        [FEEDBACK, ..] => Err(format!("`feedback` has one command: `list`.\n\n{}", usage(command))),
        _ => Err("This is not a command Agent answers in a terminal: use `triage`, `trace summary` or `feedback list`.".to_string()),
    }
}

/// This program as a shell takes it.
fn program(host: &Host) -> String {
    if host.exe.is_empty() { "Agent".to_string() } else { format!("\"{}\"", host.exe) }
}

fn files_text(session: &triage::Prepared) -> String {
    format!("The triage prompt and machine context were written to:\n  {}\n  {}", session.playbook.display(), session.context.display())
}

fn run_triage(args: &[String], env: &Env, host: &Host, io: &mut Io, requested: Option<&'static AgentCli>, model: Option<&str>) -> Result<i32, String> {
    let program = program(host);
    let facts = triage::Facts { now_ms: host.now_ms, os: host.os.clone(), app: host.app.clone(), policy: host.policy.clone(), trace_summary: format!("{program} trace summary --since 30m") };
    let session = triage::prepare(env, triage::Entry::Cli { launched_as: &format!("{program} {}", args.join(" ")) }, &facts)?;
    let by_hand = "Paste the prompt file into any coding agent to run triage by hand.";
    let installed: Vec<(&'static AgentCli, PathBuf)> = AGENTS.iter().filter_map(|agent| env.program(agent.command).map(|path| (agent, path))).collect();
    let chosen = match requested {
        Some(requested) => Some(installed.iter().find(|(agent, _)| agent.id == requested.id).ok_or_else(|| {
            format!("`{}` is not installed or was not found on PATH.\n\n{}\n\nInstall it, name another with --agent, or: {}", requested.command, files_text(&session), by_hand.to_lowercase())
        })?),
        None if installed.len() > 1 && !host.interactive => {
            let flags: Vec<String> = installed.iter().map(|(agent, _)| format!("--agent {}", agent.id)).collect();
            return Err(format!("Multiple supported agent CLIs are installed and there is no terminal to ask which to use. Re-run with {}.\n\n{}", flags.join(" or "), files_text(&session)));
        }
        None if installed.len() > 1 => match pick(&installed, io) {
            Some(picked) => Some(picked),
            None => {
                let _ = writeln!(io.out, "\nNo agent started.");
                return Ok(0);
            }
        },
        None => installed.first(),
    };
    let Some((agent, path)) = chosen else {
        let commands: Vec<&str> = AGENTS.iter().map(|agent| agent.command).collect();
        let _ = writeln!(io.out, "No supported agent CLI ({}) was found on this machine.\n\n{}\n\n{by_hand}", commands.join(", "), files_text(&session));
        return Ok(0);
    };
    let prompt = triage::launch_prompt(&session.playbook);
    let retry = format!("{}\n\nTo retry, start `{}` yourself with any flags it suggested, or use any coding agent, and give it this prompt:\n{prompt}", files_text(&session), agent.command);
    // The agent starts in the session's folder, so it is run by the full path found on PATH.
    let mut command = Command::new(path);
    if let Some(model) = model {
        command.args(["--model", model]);
    }
    command.args(agent.prompt_args).arg(&prompt).current_dir(&session.dir);
    let _ = writeln!(io.out, "Starting {}. It will ask what went wrong.\n", agent.label);
    let _ = io.out.flush();
    (host.before_agent)();
    let status = command.status().map_err(|error| format!("Could not start `{}`: {error}.\n\n{retry}", agent.command))?;
    // Ended by a signal: there is no code to pass on.
    let code = status.code().unwrap_or(FAILED);
    if code != 0 {
        let state = agent.state.map(|(variable, folder)| {
            let dir = env.var(variable).map(PathBuf::from).unwrap_or_else(|| env.home.join(folder));
            format!("{} keeps its state in {}.\nIf that drive is out of space, free some up or set {variable} to a folder on another drive.\n\n", agent.label, dir.display())
        });
        let _ = writeln!(io.out, "\n{} exited with code {code}.\n\n{}{retry}", agent.label, state.unwrap_or_default());
    }
    Ok(code)
}

/// Asks which of the installed agents to run, until a line names one by its number or its id. None at the end of
/// the input: nobody is there to answer.
fn pick<'a>(installed: &'a [(&'static AgentCli, PathBuf)], io: &mut Io) -> Option<&'a (&'static AgentCli, PathBuf)> {
    let menu: String = installed.iter().enumerate().map(|(index, (agent, _))| format!("  [{}] {}\n", index + 1, agent.label)).collect();
    loop {
        let _ = write!(io.out, "Run triage with:\n{menu}> ");
        let _ = io.out.flush();
        let mut answer = String::new();
        if io.input.read_line(&mut answer).unwrap_or(0) == 0 {
            return None;
        }
        let answer = answer.trim();
        let picked = installed.iter().enumerate().find(|(index, (agent, _))| (index + 1).to_string() == answer || agent.id == answer.to_lowercase());
        if let Some((_, picked)) = picked {
            return Some(picked);
        }
    }
}

fn list_feedback(env: &Env, host: &Host, io: &mut Io, json: bool) -> Result<i32, String> {
    let unreadable = |error: String| format!("Could not read this machine's feedback reports: {error}");
    // The settings first, from the files alone, so Off never opens the reports.
    let settings = feedback::settings(env, &Layers::from_files(&env.root, &host.policy).map_err(unreadable)?);
    if settings.effective_mode == FeedbackMode::Off {
        return Err(match settings.off_because {
            Some(reason) if settings.mode != FeedbackMode::Off => format!("Agent feedback is off on this machine: {reason}."),
            _ => feedback::OFF_MESSAGE.to_string(),
        });
    }
    let reports = feedback::read_reports(&env.root, feedback::LIST_LIMIT).map_err(unreadable)?;
    let text = if json { format!("{}\n", serde_json::to_string_pretty(&reports).map_err(|error| error.to_string())?) } else { feedback::list_text(&reports) };
    let _ = write!(io.out, "{text}");
    Ok(0)
}

/// While an agent owns the terminal, Ctrl-C is its to handle. The app must outlive it to pass its exit code on, so an
/// interrupt here does nothing. A handler, not "ignore": an ignored signal would stay ignored in the agent, and a
/// handler goes back to the default there.
#[cfg(unix)]
fn leave_interrupt_to_the_agent() {
    unsafe extern "C" {
        fn signal(signal: i32, handler: usize) -> usize;
    }
    extern "C" fn keep_waiting(_signal: i32) {}
    const SIGINT: i32 = 2;
    // Safe: the handler does nothing, so it is safe at any point of the program.
    unsafe { signal(SIGINT, keep_waiting as extern "C" fn(i32) as usize) };
}

#[cfg(not(unix))]
fn leave_interrupt_to_the_agent() {}
