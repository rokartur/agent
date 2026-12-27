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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::env::test_support::{env, scratch};
    use super::*;

    const NOW: u64 = 1_797_786_311_000;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    fn host(root: &Path, interactive: bool) -> Host {
        Host { now_ms: NOW, policy: root.join("no-policy.json"), exe: "/fake/Agent".into(), os: "fakeos fake64".into(), app: "not running".into(), interactive, before_agent: || {} }
    }

    /// Runs `line` and returns its exit code with what it printed and what it complained of.
    fn run_line(line: &str, env: &Env, host: &Host, typed: &str) -> (i32, String, String) {
        let (mut out, mut err, mut input) = (Vec::new(), Vec::new(), typed.as_bytes());
        let code = execute(&words(line), env, host, &mut Io { out: &mut out, err: &mut err, input: &mut input });
        (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    #[test]
    fn only_the_three_words_in_first_place_are_commands() {
        assert_eq!(WORDS, ["triage", "trace", "feedback"]);
        // None before the system is touched: the window opens, and a folder of that name opens as a path.
        for line in ["Agent", "Agent ./triage", "Agent /Users/fake-user/trace", "Agent --remote-debugging-port=9222", "Agent my-project triage", "Agent Triage", "Agent --triage", "Agent doctor"] {
            assert_eq!(run(&words(line)), None, "{line}");
        }
    }

    #[test]
    fn the_arguments_read_into_a_command_or_say_what_is_wrong() {
        let parse = |line: &str| parse(&words(line));
        assert_eq!(parse("triage"), Ok(Parsed::Triage { agent: None, model: None }));
        assert_eq!(parse("triage --agent antigravity --model fake-model-1"), Ok(Parsed::Triage { agent: Some(&AGENTS[3]), model: Some("fake-model-1".into()) }));
        assert_eq!(parse("triage --model=fake-model-1 --agent=agent"), Ok(Parsed::Triage { agent: Some(&AGENTS[0]), model: Some("fake-model-1".into()) }));
        assert_eq!(parse("trace summary"), Ok(Parsed::TraceSummary { since: None, limit: 25 }));
        assert_eq!(parse("trace summary --since 2h --limit=3"), Ok(Parsed::TraceSummary { since: Some(Duration::from_secs(7200)), limit: 3 }));
        assert_eq!(parse("feedback list"), Ok(Parsed::FeedbackList { json: false }));
        assert_eq!(parse("feedback list --json"), Ok(Parsed::FeedbackList { json: true }));
        for (line, help) in [
            ("triage --help", "Usage: Agent triage [--agent agent|claude|codex|antigravity] [--model <id>]\n"),
            ("trace -h", "Usage: Agent trace summary [--since 30m] [--limit 25]\n"),
            ("feedback list --help", "Usage: Agent feedback list [--json]\n"),
        ] {
            match parse(line) {
                Ok(Parsed::Help(usage)) => assert!(usage.starts_with(help), "{usage}"),
                other => panic!("{line}: {other:?}"),
            }
        }
        for (line, problem) in [
            ("triage --agent cursor", "`cursor` is not an agent CLI triage starts.\n\nUsage: Agent triage "),
            ("triage --agent", "`--agent` needs a value.\n\nUsage: Agent triage "),
            ("triage --model=", "`--model` needs a value.\n\nUsage: Agent triage "),
            ("triage my-folder", "`my-folder` is not an option of this command.\n\nUsage: Agent triage "),
            ("trace", "`trace` has one command: `summary`.\n\nUsage: Agent trace summary "),
            ("trace tail", "`trace` has one command: `summary`.\n\nUsage: Agent trace summary "),
            ("trace summary --since soon", "`--since` takes a time such as 30m or 2h, not `soon`.\n\nUsage: Agent trace summary "),
            ("trace summary --limit 0", "`--limit` takes a whole number above zero, not `0`.\n\nUsage: Agent trace summary "),
            ("trace summary --limit many", "`--limit` takes a whole number above zero, not `many`.\n\nUsage: Agent trace summary "),
            ("trace summary --json", "`--json` is not an option of this command.\n\nUsage: Agent trace summary "),
            ("feedback", "`feedback` has one command: `list`.\n\nUsage: Agent feedback list "),
            ("feedback list --json=yes", "`--json=yes` is not an option of this command.\n\nUsage: Agent feedback list "),
            ("feedback send", "`feedback` has one command: `list`.\n\nUsage: Agent feedback list "),
        ] {
            let error = parse(line).unwrap_err();
            assert!(error.starts_with(problem), "{line}: {error}");
        }
    }

    #[test]
    fn wrong_arguments_exit_with_two_and_help_with_zero_and_neither_touches_the_store() {
        let root = scratch("cli-usage");
        let env = env(&root, &[]);
        let (code, out, err) = run_line("trace summary --limit 0", &env, &host(&root, false), "");
        assert_eq!((code, out.as_str()), (2, ""));
        assert!(err.starts_with("`--limit` takes a whole number above zero, not `0`.\n\nUsage: Agent trace summary "), "{err}");
        let (code, out, err) = run_line("triage --help", &env, &host(&root, false), "");
        assert_eq!((code, err.as_str()), (0, ""));
        assert!(out.starts_with("Usage: Agent triage [--agent agent|claude|codex|antigravity] [--model <id>]\n\nInvestigate an Agent problem"), "{out}");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_trace_summary_prints_what_the_app_recorded() {
        let root = scratch("cli-trace");
        let env = env(&root, &[]);
        let host = Host { now_ms: time::now_ms() + 1000, ..host(&root, false) };
        let (code, out, err) = run_line("trace summary", &env, &host, "");
        assert_eq!((code, out, err), (0, format!("No spans found in {} or its rotated files.\n", trace::trace_path(&root).display()), String::new()));
        let tracer = trace::Tracer::new(&root);
        for name in ["thread.send", "thread.send", "otlp.check"] {
            drop(tracer.span(name));
        }
        let (code, out, err) = run_line("trace summary --since 30m --limit 1", &env, &host, "");
        assert_eq!((code, err.as_str()), (0, ""));
        assert!(out.starts_with("3 spans ended from "), "{out}");
        let rows: Vec<Vec<&str>> = out.lines().skip(2).take(2).map(|row| row.split_whitespace().collect()).collect();
        assert_eq!(rows[0], ["NAME", "COUNT", "/MIN", "P50", "P90", "MAX", "INTERRUPTED", "FAILED"]);
        assert_eq!(rows[1][..2], ["thread.send", "2"]);
        assert!(out.ends_with("\n1 more span name. Use --limit to show more.\n"), "{out}");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn report(id: &str, subject: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id, "thread": "thread-1", "turn": 3, "created_at": "2026-12-20T17:05:11Z", "kind": "bug", "subject": subject,
            "expected": "A summary", "actual": "Nothing", "workaround": "", "user_requested": true, "trace": null, "source": "agent",
        })
    }

    fn save_reports(root: &Path, reports: &[serde_json::Value]) {
        std::fs::create_dir_all(root.join("feedback")).unwrap();
        std::fs::write(feedback::reports_path(root), serde_json::json!({ "version": 1, "requests": [], "reports": reports }).to_string()).unwrap();
    }

    #[test]
    fn the_feedback_list_prints_the_newest_reports_first_as_lines_or_as_json() {
        let root = scratch("cli-feedback");
        let env = env(&root, &[]);
        let host = host(&root, false);
        // No report file yet: an empty list, not an error.
        assert_eq!(run_line("feedback list", &env, &host, ""), (0, String::new(), String::new()));
        assert_eq!(run_line("feedback list --json", &env, &host, ""), (0, "[]\n".to_string(), String::new()));
        save_reports(&root, &[report("r1", "agent update"), report("r2", "general")]);
        let (code, out, err) = run_line("feedback list", &env, &host, "");
        assert_eq!((code, err.as_str()), (0, ""));
        assert_eq!(
            out,
            "2026-12-20T17:05:11Z  thread-1  bug  general  approved  local\n  expected: A summary\n  actual: Nothing\n2026-12-20T17:05:11Z  thread-1  bug  agent update  approved  local\n  expected: A summary\n  actual: Nothing\n"
        );
        let (code, out, _) = run_line("feedback list --json", &env, &host, "");
        let listed: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
        assert_eq!((code, listed.len(), listed[0]["id"].as_str(), listed[1]["subject"].as_str()), (0, 2, Some("r2"), Some("agent update")));
        // Fifty at most.
        save_reports(&root, &(0..60).map(|number| report(&format!("r{number}"), "general")).collect::<Vec<_>>());
        let (_, out, _) = run_line("feedback list --json", &env, &host, "");
        let listed: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
        assert_eq!((listed.len(), listed[0]["id"].as_str(), listed[49]["id"].as_str()), (50, Some("r59"), Some("r10")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_feedback_list_is_refused_while_feedback_is_off_and_never_opens_the_reports() {
        let root = scratch("cli-feedback-off");
        // Unreadable on purpose: a list that opened the file would fail on it instead of saying Off.
        std::fs::create_dir_all(root.join("feedback")).unwrap();
        std::fs::write(feedback::reports_path(&root), "{ not json").unwrap();
        std::fs::write(root.join("settings.json"), "{\"agent_feedback\":\"off\"}").unwrap();
        assert_eq!(run_line("feedback list", &env(&root, &[]), &host(&root, false), ""), (1, String::new(), format!("{}\n", feedback::OFF_MESSAGE)));
        std::fs::write(root.join("settings.json"), "{\"agent_feedback\":\"auto\"}").unwrap();
        assert_eq!(
            run_line("feedback list --json", &env(&root, &[("DO_NOT_TRACK", "1")]), &host(&root, false), ""),
            (1, String::new(), "Agent feedback is off on this machine: DO_NOT_TRACK is set.\n".to_string())
        );
        // A policy turns it off the same way.
        let policy = root.join("policy.json");
        std::fs::write(&policy, "{\"settings\":{\"agent_feedback\":\"off\"}}").unwrap();
        assert_eq!(run_line("feedback list", &env(&root, &[]), &Host { policy: policy.clone(), ..host(&root, false) }, ""), (1, String::new(), format!("{}\n", feedback::OFF_MESSAGE)));
        // On, the damaged file is reported and left as it is.
        let (code, out, err) = run_line("feedback list", &env(&root, &[]), &host(&root, false), "");
        assert_eq!((code, out.as_str()), (1, ""));
        assert!(err.starts_with("Could not read this machine's feedback reports: "), "{err}");
        assert_eq!(std::fs::read_to_string(feedback::reports_path(&root)).unwrap(), "{ not json");
        // A policy that cannot be read is no policy to ignore.
        std::fs::write(&policy, "{ not json").unwrap();
        let (code, _, err) = run_line("feedback list", &env(&root, &[]), &Host { policy, ..host(&root, false) }, "");
        assert!(code == 1 && err.starts_with("Could not read this machine's feedback reports: "), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A fake agent CLI in `bin`: it writes the folder it runs in and its arguments, one a line, beside itself, and
    /// exits with `code`.
    #[cfg(unix)]
    fn install(bin: &Path, name: &str, code: i32) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::create_dir_all(bin).unwrap();
        let script = format!("#!/bin/sh\nout=\"$0.ran\"\npwd -P > \"$out\"\nfor arg in \"$@\"; do printf '%s\\n' \"$arg\" >> \"$out\"; done\nexit {code}\n");
        std::fs::write(bin.join(name), script).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    fn ran(bin: &Path, name: &str) -> Option<Vec<String>> {
        std::fs::read_to_string(bin.join(format!("{name}.ran"))).ok().map(|text| text.lines().map(str::to_string).collect())
    }

    #[cfg(unix)]
    fn session(root: &Path) -> PathBuf {
        ade_core::workspace::canonicalize(root.join("triage").join("2026-12-20T17-05-11Z")).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn triage_hands_the_terminal_to_the_one_agent_installed_with_the_playbook_to_read() {
        let root = scratch("cli-triage-one");
        let bin = root.join("bin");
        install(&bin, "codex", 0);
        let env = env(&root, &[("PATH", bin.to_str().unwrap())]);
        let (code, out, err) = run_line("triage --model fake-model-1", &env, &host(&root, false), "");
        assert_eq!((code, out.as_str(), err.as_str()), (0, "Starting Codex. It will ask what went wrong.\n\n", ""));
        let dir = session(&root);
        let prompt = format!(
            "Read the file \"{}\" and follow its instructions exactly: it is your Agent triage playbook, and it starts with asking the user what went wrong.",
            root.join("triage").join("2026-12-20T17-05-11Z").join("triage-playbook.md").display()
        );
        assert_eq!(ran(&bin, "codex").unwrap(), [dir.display().to_string(), "--model".to_string(), "fake-model-1".to_string(), prompt]);
        let context = std::fs::read_to_string(dir.join("context.md")).unwrap();
        assert!(context.contains("- Launched as: \"/fake/Agent\" triage --model fake-model-1\n- App process: not running\n"), "{context}");
        assert!(context.contains("- Trace summary (prints counts, rates and durations by span name): \"/fake/Agent\" trace summary --since 30m\n"), "{context}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn triage_starts_the_agent_asked_for_and_antigravity_stays_open_after_the_prompt() {
        let root = scratch("cli-triage-asked");
        let bin = root.join("bin");
        for name in ["agent", "claude", "agy"] {
            install(&bin, name, 0);
        }
        let env = env(&root, &[("PATH", bin.to_str().unwrap())]);
        let (code, out, _) = run_line("triage --agent antigravity", &env, &host(&root, false), "");
        assert_eq!((code, out.as_str()), (0, "Starting Antigravity. It will ask what went wrong.\n\n"));
        let args = ran(&bin, "agy").unwrap();
        assert_eq!((args.len(), args[1].as_str()), (3, "--prompt-interactive"));
        assert!(args[2].starts_with("Read the file \""));
        assert!(ran(&bin, "agent").is_none() && ran(&bin, "claude").is_none());
        // One that is not installed: nothing starts, and the files it would have read are named.
        let (code, out, err) = run_line("triage --agent codex", &env, &host(&root, true), "1\n");
        assert_eq!((code, out.as_str()), (1, ""));
        let files = root.join("triage").join("2026-12-20T17-05-11Z-2");
        assert_eq!(
            err,
            format!(
                "`codex` is not installed or was not found on PATH.\n\nThe triage prompt and machine context were written to:\n  {}\n  {}\n\nInstall it, name another with --agent, or: paste the prompt file into any coding agent to run triage by hand.\n",
                files.join("triage-playbook.md").display(),
                files.join("context.md").display()
            )
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn triage_asks_which_agent_when_several_are_installed_and_a_terminal_is_there() {
        let root = scratch("cli-triage-pick");
        let bin = root.join("bin");
        for name in ["agent", "claude", "codex"] {
            install(&bin, name, 0);
        }
        let env = env(&root, &[("PATH", bin.to_str().unwrap())]);
        const MENU: &str = "Run triage with:\n  [1] Agent\n  [2] Claude Code\n  [3] Codex\n> ";
        // A line that names none asks again; a number picks.
        let (code, out, _) = run_line("triage", &env, &host(&root, true), "9\n\n2\n");
        assert_eq!((code, out), (0, format!("{MENU}{MENU}{MENU}Starting Claude Code. It will ask what went wrong.\n\n")));
        assert!(ran(&bin, "claude").is_some() && ran(&bin, "agent").is_none() && ran(&bin, "codex").is_none());
        // An id picks too, in any case.
        let (_, out, _) = run_line("triage", &env, &host(&root, true), " CODEX \n");
        assert_eq!(out, format!("{MENU}Starting Codex. It will ask what went wrong.\n\n"));
        assert!(ran(&bin, "codex").is_some());
        // The input ends: nobody answers, nothing starts.
        let (code, out, err) = run_line("triage", &env, &host(&root, true), "");
        assert_eq!((code, out, err), (0, format!("{MENU}\nNo agent started.\n"), String::new()));
        assert!(ran(&bin, "agent").is_none());
        // No terminal: no question, and the way to choose is named.
        let (code, out, err) = run_line("triage", &env, &host(&root, false), "1\n");
        assert_eq!((code, out.as_str()), (1, ""));
        assert!(err.starts_with("Multiple supported agent CLIs are installed and there is no terminal to ask which to use. Re-run with --agent agent or --agent claude or --agent codex.\n\nThe triage prompt and machine context were written to:\n"), "{err}");
        assert!(ran(&bin, "agent").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn triage_without_an_agent_cli_says_where_the_files_are() {
        let root = scratch("cli-triage-none");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let env = env(&root, &[("PATH", bin.to_str().unwrap())]);
        let (code, out, err) = run_line("triage", &env, &host(&root, true), "");
        let dir = root.join("triage").join("2026-12-20T17-05-11Z");
        assert_eq!(
            (code, out, err),
            (
                0,
                format!(
                    "No supported agent CLI (agent, claude, codex, agy) was found on this machine.\n\nThe triage prompt and machine context were written to:\n  {}\n  {}\n\nPaste the prompt file into any coding agent to run triage by hand.\n",
                    dir.join("triage-playbook.md").display(),
                    dir.join("context.md").display()
                ),
                String::new()
            )
        );
        assert!(dir.join("triage-playbook.md").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn an_agent_that_fails_passes_its_code_on_with_how_to_retry() {
        let root = scratch("cli-triage-failed");
        let bin = root.join("bin");
        install(&bin, "claude", 3);
        let moved = env(&root, &[("PATH", bin.to_str().unwrap()), ("CLAUDE_CONFIG_DIR", "/Volumes/fake/claude")]);
        let (code, out, err) = run_line("triage", &moved, &host(&root, false), "");
        let dir = root.join("triage").join("2026-12-20T17-05-11Z");
        let prompt = triage::launch_prompt(&dir.join("triage-playbook.md"));
        assert_eq!(
            (code, out, err),
            (
                3,
                format!(
                    "Starting Claude Code. It will ask what went wrong.\n\n\nClaude Code exited with code 3.\n\nClaude Code keeps its state in /Volumes/fake/claude.\nIf that drive is out of space, free some up or set CLAUDE_CONFIG_DIR to a folder on another drive.\n\nThe triage prompt and machine context were written to:\n  {}\n  {}\n\nTo retry, start `claude` yourself with any flags it suggested, or use any coding agent, and give it this prompt:\n{prompt}\n",
                    dir.join("triage-playbook.md").display(),
                    dir.join("context.md").display()
                ),
                String::new()
            )
        );
        // Agent's own CLI has no state folder to move, and the default folder is the home's.
        let other = scratch("cli-triage-failed-agent");
        let bin = other.join("bin");
        install(&bin, "agent", 1);
        install(&bin, "codex", 1);
        let (code, out, _) = run_line("triage --agent agent", &env(&other, &[("PATH", bin.to_str().unwrap())]), &host(&other, false), "");
        assert!(code == 1 && out.contains("\nAgent exited with code 1.\n\nThe triage prompt and machine context were written to:\n") && !out.contains("keeps its state"), "{out}");
        let (_, out, _) = run_line("triage --agent codex", &env(&other, &[("PATH", bin.to_str().unwrap())]), &host(&other, false), "");
        assert!(out.contains("\nCodex keeps its state in /Users/fake-user/.codex.\nIf that drive is out of space, free some up or set CODEX_HOME to a folder on another drive.\n"), "{out}");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_cannot_start_is_reported_with_the_prompt_to_use_by_hand() {
        let root = scratch("cli-triage-unstartable");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // Found on PATH, and not a program the system runs.
        std::fs::write(bin.join("codex"), "not a program").unwrap();
        let env = env(&root, &[("PATH", bin.to_str().unwrap())]);
        let (code, out, err) = run_line("triage", &env, &host(&root, false), "");
        assert_eq!((code, out.as_str()), (1, "Starting Codex. It will ask what went wrong.\n\n"));
        assert!(err.starts_with("Could not start `codex`: "), "{err}");
        assert!(
            err.contains("\n\nThe triage prompt and machine context were written to:\n")
                && err.contains("\n\nTo retry, start `codex` yourself with any flags it suggested, or use any coding agent, and give it this prompt:\nRead the file \""),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The handler lets this process outlive an interrupt, and a program started after it still ends on one.
    #[cfg(unix)]
    #[test]
    fn an_interrupt_is_left_to_the_agent_while_it_runs() {
        use std::os::unix::process::ExitStatusExt as _;
        use std::process::Stdio;
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        const ROLE: &str = "ADE_T3_6517_DIAG_INTERRUPT_ROLE";
        const TEST: &str = "diagnostics::cli::tests::an_interrupt_is_left_to_the_agent_while_it_runs";
        if std::env::var_os(ROLE).is_none() {
            let status =
                Command::new(std::env::current_exe().unwrap()).args(["--exact", TEST, "--nocapture"]).env(ROLE, "1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap();
            assert_eq!((status.code(), status.signal()), (Some(0), None));
            return;
        }
        leave_interrupt_to_the_agent();
        // Safe: both PIDs are this test's own, this process and the child it just started.
        assert_eq!(unsafe { kill(std::process::id() as i32, 2) }, 0);
        std::thread::sleep(Duration::from_millis(100));
        let mut child = Command::new("/bin/sleep").arg("600").stdin(Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(unsafe { kill(child.id() as i32, 2) }, 0);
        assert_eq!(child.wait().unwrap().signal(), Some(2));
    }
}
