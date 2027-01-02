//! The MCP tools a project always allows Codex to run: what a new session gets and the list the tool settings show.

use std::sync::Mutex;

use ade_core::agents::codex::mcp_tools::{Approval, Policy};
use ade_core::agents::{self, Launch};
use ade_core::store::{SessionMeta, Store};

use crate::shell::State;

#[tauri::command]
pub fn codex_mcp_tool_approvals(store: State<Mutex<Store>>, project: String, revoke: Vec<Approval>) -> Result<Vec<Approval>, String> {
    let store = store.lock().unwrap();
    if store.project(&project).is_none() && !store.sessions().iter().any(|session| !session.private && session.remote_host().is_none() && session.project() == project) {
        return Ok(vec![]);
    }
    Policy::settings(&store.root, &project, &revoke)
}

/// A private thread leaves nothing behind, a bot asks its owner each time, and another computer's thread has its
/// project there.
pub(super) fn apply(store: &Store, meta: &SessionMeta, command: &[String], launch: &mut Launch) {
    if !meta.private && meta.bot.is_empty() && meta.remote_host().is_none() && !agents::attaches(command) && agents::speaks_codex(command) {
        launch.codex_mcp_approvals = Policy::new(&store.root, meta.project(), &meta.account);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_codex_thread_that_is_kept_remembers_approvals() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path()).unwrap();
        let project = root.path().to_str().unwrap();
        let offered = |command: &[&str], private: bool, bot: &str| {
            let mut launch = Launch::default();
            let meta = SessionMeta { cwd: project.into(), private, bot: bot.into(), ..Default::default() };
            apply(&store, &meta, &command.iter().map(|arg| arg.to_string()).collect::<Vec<_>>(), &mut launch);
            launch.codex_mcp_approvals.is_some()
        };
        assert!(offered(&["codex", "app-server"], false, ""));
        assert!(!offered(&["codex", "app-server"], true, ""));
        assert!(!offered(&["codex", "app-server"], false, "bot"));
        assert!(!offered(&["claude-agent-acp"], false, ""));
    }
}
