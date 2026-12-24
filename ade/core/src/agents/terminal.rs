//! The `terminal` adapter: any agent CLI in its own TUI, in a terminal of the session's worktree. A command
//! `["terminal", program, args...]` picks it. The prompt is typed into the TUI; everything else happens there.

use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use super::Launch;
use crate::event::{Event, Tokens};
use crate::terminal::{self, Terminal};

pub struct Tui {
    terminal: Arc<Terminal>,
}

/// Starts `command` in a terminal named `agent`, so its scrollback comes back when the session's agent starts again.
/// Claude Code gets the agent session id `resume`, or a new one, so a restart and the chat adapter resume it.
pub fn start(command: &[String], launch: &Launch, cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Tui, String> {
    start_named(command, launch, cwd, resume, events, "agent")
}

/// Each window session owns an independent process, even when two use the same directory.
pub fn start_window(command: &[String], launch: &Launch, cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Tui, String> {
    start_named(command, launch, cwd, resume, events, &format!("agent-window-{}", new_uuid()))
}
fn start_named(command: &[String], launch: &Launch, cwd: &str, resume: &str, events: async_channel::Sender<Event>, name: &str) -> Result<Tui, String> {
    let Some(program) = command.first() else {
        return Err("The terminal agent command is empty.".into());
    };
    crate::workspace::pull_request::refuse(Path::new(cwd), &format!("{program} in a terminal"))?;
    let mut env = super::secrets(&launch.env)?;
    let start = super::how_to_start(program, &env);
    env.extend(start.env.iter().map(|(key, value)| (key.to_string(), value.to_string())));
    let mut argv = vec![start.program];
    argv.extend(start.args.into_iter().chain(command[1..].iter().cloned()));
    if !is_claude(program) {
        return Ok(Tui { terminal: terminal::spawn(cwd, name, Some(&argv), &env, name == "agent")? });
    }
    let session = if resume.is_empty() { new_uuid() } else { resume.to_string() };
    // `--resume` refuses an id Claude Code has no transcript for: one whose TUI exited before its first prompt.
    let resumed = claude_transcript(launch.var("CLAUDE_CONFIG_DIR"), &session).is_some_and(|transcript| transcript.is_file());
    argv.extend([if resumed { "--resume" } else { "--session-id" }.to_string(), session.clone()]);
    let tui = Tui { terminal: terminal::spawn(cwd, name, Some(&argv), &env, name == "agent")? };
    let _ = events.try_send(Event::Started { private: false, agent_session: session, resumed, version: String::new() });
    Ok(tui)
}

/// The chat command that resumes this TUI's agent session: Claude Code's ACP bridge for Claude Code.
pub fn chat_command(command: &[String]) -> Option<Vec<String>> {
    command.first().filter(|program| is_claude(program)).map(|_| vec!["claude-agent-acp".to_string()])
}

fn is_claude(program: &str) -> bool {
    Path::new(program).file_name().is_some_and(|name| name == "claude")
}

/// Where Claude Code keeps the transcript of session `id`, under any project folder of its config directory `config`,
/// or of the app's own.
fn claude_transcript(config: Option<&str>, id: &str) -> Option<PathBuf> {
    let config = config.map(PathBuf::from).or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from)).or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".claude")))?;
    let file = format!("{id}.jsonl");
    std::fs::read_dir(config.join("projects")).ok()?.flatten().map(|project| project.path().join(&file)).find(|path| path.is_file())
}

/// A random version 4 UUID, the form `--session-id` takes. Each `RandomState` is keyed anew.
fn new_uuid() -> String {
    let mut bytes = [0u8; 16];
    for half in bytes.chunks_mut(8) {
        half.copy_from_slice(&std::collections::hash_map::RandomState::new().build_hasher().finish().to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

impl Tui {
    pub fn terminal(&self) -> Arc<Terminal> {
        self.terminal.clone()
    }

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

    /// An exited TUI does not work, whatever its last hook said.
    pub fn working(&self) -> bool {
        !self.exited() && self.terminal.activity() == terminal::Activity::Working
    }

    pub fn exited(&self) -> bool {
        self.terminal.exit_status().is_some()
    }

    /// Ends the TUI; its scrollback stays on disk for the next start. The SIGHUP goes out before this returns, so the
    /// handle has nothing left to wait for.
    pub fn close(&self) -> std::thread::JoinHandle<()> {
        self.terminal.remove(false);
        std::thread::spawn(|| {})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_uuid_has_the_version_4_form_and_differs_each_time() {
        let (one, two) = (new_uuid(), new_uuid());
        assert_ne!(one, two);
        let groups: Vec<usize> = one.split('-').map(str::len).collect();
        assert_eq!(groups, [8, 4, 4, 4, 12], "{one}");
        assert_eq!(&one[14..15], "4", "{one}");
        assert!(["8", "9", "a", "b"].contains(&&one[19..20]), "{one}");
    }

    #[test]
    fn only_claude_code_has_a_chat_command() {
        assert_eq!(chat_command(&["/opt/bin/claude".into(), "--model".into(), "opus".into()]), Some(vec!["claude-agent-acp".to_string()]));
        assert_eq!(chat_command(&["codex".into()]), None);
    }
}
