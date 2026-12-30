//! What the window's commands make of the other modules' results: a found project as the page reads it, an imported
//! conversation as the rows of an Agent thread, and the providers page's sign-in command as the program a sign-in runs.

use std::path::Path;

use super::auth::Launch;
use super::history::{Role, Source, Thread};
use super::scan::Candidate;
use super::types::{ProjectCandidate, ProjectGit};

/// A row of an imported thread, before the session log gives it its sequence number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    User(String),
    TurnStart,
    Agent(String),
    TurnEnd,
    Notice(String),
}

pub fn candidate(candidate: Candidate) -> ProjectCandidate {
    ProjectCandidate {
        path: candidate.path.to_string_lossy().into_owned(),
        title: candidate.title,
        git: candidate.git.map(|git| ProjectGit { remote_key: git.remote_key, repository: git.repository }),
        thread_count: u32::try_from(candidate.thread_count).unwrap_or(u32::MAX),
        last_active_at: candidate.last_active,
        sources: candidate.sources.iter().map(|source| source.id().to_string()).collect(),
        added: candidate.added,
    }
}

/// The agent's name as the thread says it.
pub fn agent_name(source: Source) -> &'static str {
    match source {
        Source::Claude => "Claude Code",
        Source::Codex => "Codex",
        Source::Pi => "Pi",
    }
}

/// The rows of an imported conversation, each with its time in milliseconds since the Unix epoch. A prompt opens a
/// turn its answers fill; the next prompt or the end closes it. Where the import left messages out, between the first
/// prompt and the newest ones, a notice says how many and where they still are.
pub fn rows(thread: &Thread, source: Source) -> Vec<(Row, u64)> {
    let mut rows = Vec::new();
    let mut open: Option<u64> = None;
    for (index, message) in thread.messages.iter().enumerate() {
        if index == 1 && thread.omitted > 0 {
            if let Some(at) = open.take() {
                rows.push((Row::TurnEnd, at));
            }
            let messages = if thread.omitted == 1 { "message was" } else { "messages were" };
            let text = format!("{} earlier {messages} not imported. They stay in {}'s own history.", thread.omitted, agent_name(source));
            rows.push((Row::Notice(text), message.at));
        }
        match message.role {
            Role::User => {
                if let Some(at) = open.take() {
                    rows.push((Row::TurnEnd, at));
                }
                rows.push((Row::User(message.text.clone()), message.at));
                rows.push((Row::TurnStart, message.at));
            }
            Role::Assistant => {
                if open.is_none() {
                    rows.push((Row::TurnStart, message.at));
                }
                rows.push((Row::Agent(message.text.clone()), message.at));
            }
        }
        open = Some(message.at);
    }
    if let Some(at) = open {
        rows.push((Row::TurnEnd, at));
    }
    rows
}

/// The program and variables of the providers page's sign-in command, which is `/usr/bin/env NAME=value… program
/// arguments…` for an account and starts with the program for the agent's own login. None for one it cannot read,
/// such as the PowerShell line Windows gets for an account: that sign-in goes through a terminal.
pub fn launch(command: &[String], home: &Path) -> Option<Launch> {
    let mut rest = command;
    let mut env = Vec::new();
    if rest.first().is_some_and(|first| first == "/usr/bin/env") {
        rest = &rest[1..];
        while let Some((name, value)) = rest.first().and_then(|arg| arg.split_once('=')).filter(|(name, _)| variable_name(name)) {
            env.push((name.to_string(), value.to_string()));
            rest = &rest[1..];
        }
    }
    let program = rest.first().filter(|program| !program.is_empty())?;
    let file = Path::new(program).file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    if file.starts_with("powershell") || file.starts_with("pwsh") {
        return None;
    }
    Some(Launch { program: program.clone(), args: rest[1..].to_vec(), env, home: home.to_path_buf() })
}

fn variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first == '_' || first.is_ascii_alphabetic()) && chars.all(|char| char == '_' || char.is_ascii_alphanumeric())
}
