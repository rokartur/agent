//! Which of the saved sessions a list shows, how it says when each changed, and whether a stopped one is gone
//! (`cli-sessions.tsx`, `cli-session-stop.ts`).

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use ade_host::cli_sessions::CliSession;

use super::Saved;

pub const UNTITLED: &str = "Untitled session";

/// The branches the attached agent knows its sessions by, and its own.
pub struct Branches {
    pub own: String,
    pub of: HashMap<String, String>,
}

/// What narrows the list.
#[derive(Default)]
pub struct Filter<'a> {
    pub words: &'a str,
    /// Only the sessions of the workspace in front; a resume alone asks it.
    pub workspace: bool,
    pub branches: Option<&'a Branches>,
    /// Only the sessions of the branch in front.
    pub branch: bool,
}

/// The sessions `what` offers, by their places in `sessions`.
pub fn shown(sessions: &[CliSession], what: Saved, filter: &Filter) -> Vec<usize> {
    let words = filter.words.to_lowercase();
    let offered = |row: &CliSession| match what {
        Saved::Open => true,
        Saved::Attach => !row.current && row.running,
        Saved::Resume => !row.current && !row.private && row.saved.unwrap_or(!row.running) && (!filter.workspace || row.same_workspace),
    };
    let matches = |row: &CliSession| {
        let on = filter.branches.and_then(|branches| branches.of.get(&row.session)).map_or("", String::as_str);
        if filter.branch && filter.branches.is_some_and(|branches| !branches.own.is_empty() && branches.own != on) {
            return false;
        }
        let state = if row.running { "running" } else { "saved" };
        let text = [&row.title, on, &row.cwd, &row.session, state, if row.busy { "working" } else { "" }].join(" ").to_lowercase();
        words.split_whitespace().all(|word| text.contains(word))
    };
    (0..sessions.len()).filter(|&at| offered(&sessions[at]) && matches(&sessions[at])).collect()
}

/// The title a row and its buttons show.
pub fn title(row: &CliSession) -> &str {
    match row.title.as_str() {
        _ if row.private => "Private session",
        "" => UNTITLED,
        title => title,
    }
}

/// How long ago `at` was, in the shortest words.
pub fn age(at: u64, now: u64) -> String {
    let minutes = now.saturating_sub(at) / 60_000;
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

/// The computer an agent's command runs on, None for this one.
pub fn host(command: &[String]) -> Option<String> {
    let at = command.iter().position(|word| word == "--on")?;
    command.get(at + 1).filter(|name| !name.is_empty() && *name != "local").cloned()
}

/// Some hosts say a session stopped just before they take it off the list. Reads only the list again: never sends
/// another stop, nor hides a new server under the same name.
pub async fn wait_for_stopped(
    session: &str,
    pid: u32,
    pause: impl AsyncFn(Duration),
    mut refresh: impl AsyncFnMut() -> Result<Rc<Vec<CliSession>>, String>,
) -> Result<(), String> {
    for delay in [0, 100, 300] {
        if delay > 0 {
            pause(Duration::from_millis(delay)).await;
        }
        let listed = refresh().await?;
        if !listed.iter().any(|row| row.running && row.session == session && row.pid == Some(pid)) {
            return Ok(());
        }
    }
    Err("The server accepted the stop request but still appears in the list. Refresh to check its status.".into())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use ade_host::shell::task::block_on;
    use serde_json::json;

    use super::*;

    fn row(session: &str, change: impl FnOnce(&mut CliSession)) -> CliSession {
        let mut row: CliSession = serde_json::from_value(json!({ "session": session, "title": session, "cwd": "/w", "running": false, "busy": false })).unwrap();
        change(&mut row);
        row
    }

    fn names(sessions: &[CliSession], what: Saved, filter: &Filter) -> Vec<String> {
        shown(sessions, what, filter).into_iter().map(|at| sessions[at].session.clone()).collect()
    }

    fn live(session: &str, pid: u32, running: bool) -> CliSession {
        row(session, |row| (row.pid, row.running) = (Some(pid), running))
    }

    /// Waits for `id` with 42 to go, over the answers in turn; the last one repeats. Also says how often it asked.
    fn wait(answers: Vec<Result<Rc<Vec<CliSession>>, String>>) -> (Result<(), String>, usize) {
        let asked = Cell::new(0);
        let refresh = async || {
            asked.set(asked.get() + 1);
            answers[(asked.get() - 1).min(answers.len() - 1)].clone()
        };
        let gone = block_on(wait_for_stopped("id", 42, async |_| {}, refresh));
        (gone, asked.get())
    }

    #[test]
    fn only_refreshes_while_the_exact_session_and_server_still_appear_together() {
        let changed = vec![live("id", 55, true), live("new", 42, true), live("id", 42, false)];
        assert_eq!(wait(vec![Ok(Rc::new(vec![live("id", 42, true)])), Ok(Rc::new(changed))]), (Ok(()), 2));
    }

    #[test]
    fn leaves_an_actionable_error_if_the_process_stays_visible() {
        let (gone, asked) = wait(vec![Ok(Rc::new(vec![live("id", 42, true)]))]);
        assert!(gone.unwrap_err().contains("Refresh"));
        assert_eq!(asked, 3);
    }

    #[test]
    fn does_not_keep_contacting_a_host_that_rejected_a_refresh() {
        assert_eq!(wait(vec![Err("offline".into())]), (Err("offline".into()), 1));
    }

    #[test]
    fn each_list_offers_only_what_it_can_use() {
        let sessions = [
            row("here", |row| row.current = true),
            row("saved", |row| row.same_workspace = true),
            row("elsewhere", |_| {}),
            row("live", |row| row.running = true),
            row("both", |row| (row.running, row.saved, row.same_workspace) = (true, Some(true), true)),
            row("private", |row| (row.private, row.running) = (true, true)),
        ];
        assert_eq!(names(&sessions, Saved::Open, &Filter::default()).len(), 6);
        assert_eq!(names(&sessions, Saved::Attach, &Filter::default()), ["live", "both", "private"]);
        assert_eq!(names(&sessions, Saved::Resume, &Filter::default()), ["saved", "elsewhere", "both"]);
        assert_eq!(names(&sessions, Saved::Resume, &Filter { workspace: true, ..Filter::default() }), ["saved", "both"]);
    }

    #[test]
    fn words_find_a_session_by_its_title_folder_state_and_branch() {
        let sessions = [row("a", |row| row.title = "Fix the Parser".into()), row("b", |row| (row.running, row.busy) = (true, true))];
        let branches = Branches { own: "main".into(), of: [("a".to_string(), "main".to_string()), ("b".into(), "topic".into())].into() };
        let find = |words, branch| names(&sessions, Saved::Open, &Filter { words, branch, branches: Some(&branches), ..Filter::default() });
        assert_eq!(find("  parser /W ", false), ["a"]);
        assert_eq!(find("running working", false), ["b"]);
        assert_eq!(find("topic", false), ["b"]);
        assert_eq!(find("", true), ["a"]);
        assert!(find("parser running", false).is_empty());
    }

    #[test]
    fn a_command_names_its_computer() {
        let on = |words: &[&str]| host(&words.iter().map(|word| word.to_string()).collect::<Vec<_>>());
        assert_eq!(on(&["agent", "serve", "--on", "studio"]).as_deref(), Some("studio"));
        assert_eq!(on(&["agent", "serve", "--on", "local"]), None);
        assert_eq!(on(&["agent", "serve"]), None);
        assert_eq!(on(&["agent", "--on"]), None);
    }

    #[test]
    fn ages_are_short() {
        const MINUTE: u64 = 60_000;
        let ages = [0, 59_999, MINUTE, 59 * MINUTE, 60 * MINUTE, 1439 * MINUTE, 2880 * MINUTE].map(|ago| age(10_000 * MINUTE - ago, 10_000 * MINUTE));
        assert_eq!(ages, ["now", "now", "1m", "59m", "1h", "23h", "2d"]);
    }
}
