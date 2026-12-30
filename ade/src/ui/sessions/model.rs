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
        let text = [row.title.as_str(), on, &row.cwd, &row.session, state, if row.busy { "working" } else { "" }].join(" ").to_lowercase();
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
pub async fn wait_for_stopped(session: &str, pid: u32, pause: impl AsyncFn(Duration), mut refresh: impl AsyncFnMut() -> Result<Rc<Vec<CliSession>>, String>) -> Result<(), String> {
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
