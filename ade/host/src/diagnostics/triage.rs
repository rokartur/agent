//! Triage (OPS-10, OPS-11): the playbook and the machine facts a coding agent starts from when the user asks what
//! went wrong with Agent. `prepare` writes both into a folder of their own under `<root>/triage`. The window opens a
//! scratch session on them, and `triage` in a terminal hands them to an agent CLI.
//!
//! This module reads no log, session or account and sends nothing: the files name paths, and the agent reads them
//! under the user's permission mode. T3 Code clones its source before the session starts; Agent leaves that to the
//! playbook, which asks the user first.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use super::env::Env;
use super::process::Row;
use super::{cli, feedback, files, time, trace};

pub const PLAYBOOK_FILE: &str = "triage-playbook.md";
pub const CONTEXT_FILE: &str = "context.md";
/// The title of the scratch session the window opens for a triage.
pub const SESSION_TITLE: &str = "Triage Agent";
pub const PLAYBOOK: &str = include_str!("triage-playbook.md");
const REPOSITORY: &str = "https://github.com/rokartur/agent";
const FOLDER: &str = "triage";
/// The triage folders kept. An older one loses the two files written here, and goes when nothing else is in it.
const KEPT_SESSIONS: usize = 20;
const SAME_SECOND: usize = 50;

/// Where the session started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry<'a> {
    /// `triage` in a terminal, with the command line that ran.
    Cli { launched_as: &'a str },
    /// "Triage an issue" in the window.
    App,
}

/// What the context file says besides the paths. The caller reads it, so a test gives its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    pub now_ms: u64,
    pub os: String,
    /// Whether the app runs, in words.
    pub app: String,
    pub policy: PathBuf,
    /// The command line that prints the trace summary.
    pub trace_summary: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub dir: PathBuf,
    pub playbook: PathBuf,
    pub context: PathBuf,
}

/// A triage session the window made: the scratch session, and what its composer opens with.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct TriageSession {
    pub id: String,
    /// The composer's text. The user writes what went wrong after it, so the first turn carries the description.
    pub prompt: String,
    pub playbook: String,
    pub context: String,
}

/// Writes `context.md` and the playbook into a fresh `<root>/triage/<time>` folder that only the user can read.
pub fn prepare(env: &Env, entry: Entry, facts: &Facts) -> Result<Prepared, String> {
    let parent = env.root.join(FOLDER);
    let failed = |error: String| format!("Triage did not start. {error}");
    files::private_dir(&parent).map_err(failed)?;
    let dir = fresh_dir(&parent, &time::file_stamp(facts.now_ms)).map_err(failed)?;
    let prepared = Prepared { playbook: dir.join(PLAYBOOK_FILE), context: dir.join(CONTEXT_FILE), dir };
    let written =
        files::write_private(&prepared.context, context_text(env, entry, facts).as_bytes()).and_then(|()| files::write_private(&prepared.playbook, seed_prompt(&prepared.context, entry).as_bytes()));
    if let Err(error) = written {
        discard(&prepared.dir);
        return Err(failed(error));
    }
    prune(&parent);
    Ok(prepared)
}

/// What an agent CLI is started with: one line, since a Windows `.cmd` shim cannot carry a multiline argument.
pub fn launch_prompt(playbook: &Path) -> String {
    format!("Read the file \"{}\" and follow its instructions exactly: it is your Agent triage playbook, and it starts with asking the user what went wrong.", playbook.display())
}

/// What the composer of the window's triage session opens with.
pub fn app_prompt(playbook: &Path) -> String {
    format!("Read the file \"{}\" and follow it. ", playbook.display())
}

/// Whether the app runs, from the system's process list: another process of this program that is neither one of its
/// webview helpers nor a command like `triage`.
pub fn app_process(rows: &Result<Vec<Row>, String>, exe: &str, own_pid: u32) -> String {
    let rows = match rows {
        Ok(rows) if !exe.is_empty() => rows,
        _ => return "unknown (the system's process list could not be read)".to_string(),
    };
    match rows.iter().find(|row| row.pid != own_pid && is_app(&row.command, exe)) {
        Some(row) => format!("running (pid {})", row.pid),
        None => "not running (the system's process list holds no other process of this program)".to_string(),
    }
}

fn is_app(command: &str, exe: &str) -> bool {
    let name = Path::new(exe).file_name().and_then(|name| name.to_str());
    // The whole path, as the system starts the app, or the program's own name, as a shell does: `./Agent`.
    let arguments = command.strip_prefix(exe).filter(|rest| rest.is_empty() || rest.starts_with(' ')).or_else(|| {
        let (program, rest) = command.split_at(command.find(' ').unwrap_or(command.len()));
        (name.is_some() && Path::new(program).file_name().and_then(|file| file.to_str()) == name).then_some(rest)
    });
    arguments.is_some_and(|rest| {
        let mut arguments = rest.split(' ').filter(|argument| !argument.is_empty()).peekable();
        // A command answered in the terminal: this module's, or the doctor's.
        let command = arguments.peek().is_some_and(|first| cli::WORDS.contains(first) || *first == "doctor");
        !command && !arguments.any(|argument| argument.starts_with("--type=") || argument == "--fake-agent")
    })
}

/// The system and its version as an issue's OS field wants them: `macos aarch64 (macOS 26.1)`.
pub fn os_description() -> String {
    let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    match os_release() {
        Some(release) => format!("{system} ({release})"),
        None => system,
    }
}

fn os_release() -> Option<String> {
    let run = |program: &str, args: &[&str]| {
        let output = Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string()).filter(|text| output.status.success() && !text.is_empty())
    };
    if cfg!(target_os = "macos") {
        return run("/usr/bin/sw_vers", &["-productVersion"]).map(|version| format!("macOS {version}"));
    }
    if cfg!(windows) {
        return run("cmd", &["/C", "ver"]);
    }
    parse_os_release(&std::fs::read_to_string("/etc/os-release").ok()?)
}

fn parse_os_release(text: &str) -> Option<String> {
    text.lines().find_map(|line| line.strip_prefix("PRETTY_NAME=")).map(|name| name.trim().trim_matches('"').to_string()).filter(|name| !name.is_empty())
}

/// `<parent>/<stamp>`, or `<stamp>-2` and on when a triage already started this second.
fn fresh_dir(parent: &Path, stamp: &str) -> Result<PathBuf, String> {
    for attempt in 1..=SAME_SECOND {
        let dir = parent.join(if attempt == 1 { stamp.to_string() } else { format!("{stamp}-{attempt}") });
        match std::fs::create_dir(&dir) {
            Ok(()) => return files::private_dir(&dir).map(|()| dir),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("Cannot make {}: {error}. Nothing was written; check disk space and permissions, then retry.", dir.display())),
        }
    }
    Err(format!("{} already holds {SAME_SECOND} triage folders made this second. Nothing was written; try again in a moment.", parent.display()))
}

/// Takes back the two files written here; the folder goes only when nothing else is in it.
fn discard(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(CONTEXT_FILE));
    let _ = std::fs::remove_file(dir.join(PLAYBOOK_FILE));
    let _ = std::fs::remove_dir(dir);
}

/// Keeps the newest sessions. What an agent or the user left in an older folder stays.
fn prune(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    let mut sessions: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir() && path.file_name().and_then(|name| name.to_str()).is_some_and(is_stamp)).collect();
    sessions.sort();
    for dir in &sessions[..sessions.len().saturating_sub(KEPT_SESSIONS)] {
        discard(dir);
    }
}

/// Whether a folder's name is a `file_stamp`, with or without a `-2`: only those are sessions.
fn is_stamp(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() >= 20 && bytes[10] == b'T' && bytes[19] == b'Z' && bytes[..10].iter().chain(&bytes[11..19]).all(|byte| byte.is_ascii_digit() || *byte == b'-')
}

fn context_text(env: &Env, entry: Entry, facts: &Facts) -> String {
    let root = &env.root;
    let (by, launched, inside) = match entry {
        Entry::Cli { launched_as } => ("the Agent app's `triage` command in a terminal", format!("- Launched as: {launched_as}\n"), ""),
        Entry::App => ("the Agent app", String::new(), IN_APP),
    };
    let log = ade_core::log::log_path(root);
    format!(
        "# Agent triage context\n\nGenerated by {by} at {at}.\n\n\
         - App version: {version} (the Agent app that wrote this file; the bug may have happened on another build or machine)\n\
         - OS: {os}\n\
         {launched}\
         - App process: {app}\n\
         - Repo: {REPOSITORY}\n\
         {inside}\n\
         ## Paths\n\n\
         - State dir: {state}\n\
         - Settings: {settings}\n\
         - Policy (an administrator's, missing on most machines; read it, never change it): {policy}\n\
         - App log (the lines from before the last restart are in `{log_name}.1` beside it): {log}\n\
         - Trace file (ndjson, one span a line; older lines are in `.1` to `.{rotations}` beside it): {trace}\n\
         - Trace summary (prints counts, rates and durations by span name): {trace_summary}\n\
         - Session logs (one file a conversation; read only the one the user points at, and ask first): {sessions}\n\
         - Feedback reports (saved on this machine only): {reports}\n\
         - Scratch folders of the sessions without a project: {scratch}\n\
         - Accounts dir (NEVER read this): {accounts}\n\
         - SSH keys dir (NEVER read this): {ssh}\n\
         - Source cache dir (clone the repo here): {source}\n",
        at = time::iso(facts.now_ms),
        version = env.version,
        os = facts.os,
        app = facts.app,
        state = root.display(),
        settings = root.join("settings.json").display(),
        policy = facts.policy.display(),
        log_name = log.file_name().unwrap_or_default().to_string_lossy(),
        log = log.display(),
        rotations = trace::KEPT,
        trace = trace::trace_path(root).display(),
        trace_summary = facts.trace_summary,
        sessions = root.join("sessions").display(),
        reports = feedback::reports_path(root).display(),
        scratch = ade_core::workspace::scratch_root(root).display(),
        accounts = root.join("accounts").display(),
        ssh = root.join("ssh").display(),
        source = root.join(FOLDER).join("source").display(),
    )
}

const IN_APP: &str = "\n## This session runs inside Agent\n\n\
    You are a thread inside the Agent app described above. Quitting, restarting or\n\
    killing the app ends this session. When a fix needs one of those, give the user\n\
    the exact steps and let them do it. The app writes the session logs while it\n\
    runs: read them, never write them.\n";

/// The playbook file: where the session started and where the machine facts are, then the playbook itself.
fn seed_prompt(context: &Path, entry: Entry) -> String {
    let (started, follow) = match entry {
        Entry::Cli { .. } => ("in a terminal, with the app's `triage` command", "Follow the playbook below, starting by asking the user what went wrong."),
        Entry::App => ("from the Agent app", "Follow the playbook below. The message that sent you here may already describe what went wrong; if it does not, start by asking."),
    };
    format!(
        "An Agent user is having a problem with the app and started this session {started}.\n\nMachine facts (versions, OS, paths, whether the app runs) are in the triage context file:\n\n    {}\n\n{follow}\n\n---\n\n{PLAYBOOK}",
        context.display()
    )
}
