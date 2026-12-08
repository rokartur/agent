//! The `terminal` adapter: any agent CLI in its own TUI, in a terminal of the session's worktree. A command
//! `["terminal", program, args...]` picks it. The prompt is typed into the TUI; everything else happens there.

use std::sync::Arc;

use serde_json::Value;

use crate::event::Tokens;
use crate::terminal::{self, Terminal};

pub struct Tui {
    terminal: Arc<Terminal>,
}

/// Starts `command` in a terminal named `agent`, so its scrollback comes back when the session's agent starts again.
pub fn start(command: &[String], cwd: &str) -> Result<Tui, String> {
    if command.is_empty() {
        return Err("The terminal agent command is empty.".into());
    }
    Ok(Tui { terminal: terminal::spawn(cwd, "agent", Some(command), &[], true)? })
}

impl Tui {
    /// Types the prompt's text into the TUI, as a bracketed paste when the TUI asked for one, and presses Enter.
    pub fn prompt(&self, blocks: &[Value]) -> Result<(String, Option<Tokens>), String> {
        let text = blocks.iter().filter_map(|block| block["text"].as_str()).collect::<Vec<_>>().join("\n");
        let bracketed = self.terminal.screen().vt.mode(libghostty_vt::mode::Mode::BRACKETED_PASTE).unwrap_or(false);
        let typed = if bracketed { format!("\x1b[200~{text}\x1b[201~\r") } else { format!("{text}\r") };
        self.terminal.write(typed.as_bytes());
        Ok(("end_turn".into(), None))
    }

    /// Escape: Claude Code, Codex and Gemini CLI stop the running turn on it.
    pub fn cancel(&self) {
        self.terminal.write(b"\x1b");
    }

    pub fn working(&self) -> bool {
        self.terminal.activity() == terminal::Activity::Working
    }

    /// Ends the TUI; its scrollback stays on disk for the next start. The SIGHUP goes out before this returns, so the
    /// handle has nothing left to wait for.
    pub fn close(&self) -> std::thread::JoinHandle<()> {
        self.terminal.remove(false);
        std::thread::spawn(|| {})
    }
}
