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

#[cfg(test)]
mod tests {
    use super::super::history::Message;
    use super::*;

    fn message(role: Role, text: &str, at: u64) -> Message {
        Message { role, text: text.into(), at }
    }

    fn thread(messages: Vec<Message>, omitted: usize) -> Thread {
        Thread { session_id: "s".into(), title: "t".into(), model: None, messages, omitted }
    }

    #[test]
    fn prompts_open_turns_their_answers_fill() {
        let rows =
            rows(&thread(vec![message(Role::User, "fix it", 1), message(Role::Assistant, "done", 2), message(Role::Assistant, "and tested", 3), message(Role::User, "thanks", 4)], 0), Source::Claude);
        assert_eq!(
            rows,
            [
                (Row::User("fix it".into()), 1),
                (Row::TurnStart, 1),
                (Row::Agent("done".into()), 2),
                (Row::Agent("and tested".into()), 3),
                (Row::TurnEnd, 3),
                (Row::User("thanks".into()), 4),
                (Row::TurnStart, 4),
                (Row::TurnEnd, 4),
            ]
        );
    }

    #[test]
    fn left_out_messages_are_said_after_the_first_prompt() {
        let rows = rows(&thread(vec![message(Role::User, "first", 1), message(Role::Assistant, "newest answer", 9)], 120), Source::Codex);
        assert_eq!(
            rows,
            [
                (Row::User("first".into()), 1),
                (Row::TurnStart, 1),
                (Row::TurnEnd, 1),
                (Row::Notice("120 earlier messages were not imported. They stay in Codex's own history.".into()), 9),
                (Row::TurnStart, 9),
                (Row::Agent("newest answer".into()), 9),
                (Row::TurnEnd, 9),
            ]
        );
        assert!(matches!(&super::rows(&thread(vec![message(Role::User, "a", 1), message(Role::User, "b", 2)], 1), Source::Pi)[3].0, Row::Notice(text) if text.starts_with("1 earlier message was")));
    }

    #[test]
    fn the_sign_in_runs_the_program_the_providers_page_would() {
        let home = Path::new("/Users/u");
        let words = |text: &str| text.split(' ').map(str::to_string).collect::<Vec<_>>();
        let own = launch(&words("claude auth login"), home).unwrap();
        assert_eq!((own.program.as_str(), own.env.len(), own.home.as_path()), ("claude", 0, home));
        let account = launch(&words("/usr/bin/env CLAUDE_CONFIG_DIR=/Users/u/a=b /opt/claude auth login"), home).unwrap();
        assert_eq!(account.program, "/opt/claude");
        assert_eq!(account.env, [("CLAUDE_CONFIG_DIR".to_string(), "/Users/u/a=b".to_string())]);
        assert!(launch(&words("powershell.exe -NoProfile -Command x"), home).is_none());
        assert!(launch(&[], home).is_none());
        assert!(launch(&words("/usr/bin/env"), home).is_none());
    }

    #[test]
    fn a_found_project_reads_as_the_page_expects() {
        let found = Candidate {
            path: "/w/app".into(),
            title: "app".into(),
            key: "k".into(),
            sources: vec![Source::Claude, Source::Pi],
            thread_count: 4,
            last_active: 7,
            git: Some(super::super::scan::Git { remote_key: Some("github.com/o/app".into()), repository: Some("o/app".into()) }),
            added: true,
        };
        let view = candidate(found);
        assert_eq!((view.path.as_str(), view.thread_count, view.last_active_at, view.added), ("/w/app", 4, 7, true));
        assert_eq!(view.sources, ["claudeAgent", "pi"]);
        assert_eq!(view.git.unwrap().repository.as_deref(), Some("o/app"));
    }
}
